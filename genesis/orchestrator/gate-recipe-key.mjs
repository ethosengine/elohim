// Recipe-closure digest for root-just gates, in SHADOW mode: it measures and reports, and changes
// no key, no reuse decision and no signed record. gate-runner.mjs takes the shadow's own span out of
// the gate's timed span, so recorded durations do not move either; every subprocess here has a
// SIGKILL deadline and the step has one per-process budget (DEFAULT_BUDGET), after which it stops.
//
// Today a root-just project's closure material carries `recipeFile`, the blob of the WHOLE root
// justfile at the commit (gate-evidence.mjs recipeAt). Fifty-odd recipes share that file, so an
// edit to one recipe re-keys every gate that runs from it. This module computes the part of the
// justfile a given gate's recipe can depend on, from the COMMIT's bytes (`git cat-file`, then
// `just --dump --dump-format json` on a temporary copy; never the working tree), and says per gate
// whether a justfile change since the integration base would have re-keyed it. Projects whose
// `run.kind` is `just` run their own small justfile: they keep the whole-file key, and get no line.
//
// The closure, as built (closureOfDump):
//   G, always: the dump's `settings`, `assignments`, `unexports`, `aliases` and every other
//     top-level dump field except the ones named in NOT_BEHAVIOUR, plus `just --version`.
//   M, the members: the project's recipe (`run.recipe`; `--recipe` runs record no evidence, so they
//     never key), then to a fixed point every recipe a member, or G, can run:
//     (a) its `dependencies`, prior and subsequent alike;
//     (b) every token, in the argument list of a `just` INVOCATION in its shell text, that is a
//         recipe or alias name of this file. An invocation is a simple command holding a `just`
//         word (`just`, `@just`, a path ending in `/just`, `{{just_executable()}}`), anywhere in it,
//         so `exec`, `env A=1`, `time`, `timeout 9`, `nice`, `sudo` and function wrappers all count;
//         its arguments run to the end of the simple command (`;`, `&&`, `||`, `|`, `&`, an
//         unescaped newline, `(`, `)`); `$(…)` and backtick substitutions are parsed as commands of
//         their own, inside double quotes too, and so is the literal script of `sh -c`/`bash -c`.
//         just's flags and their values and `K=V` overrides are skipped; every other token that is
//         a recipe name counts, argument or not, whatever `--justfile` or a `cd` before it names
//         (over-inclusion is the safe direction). No arity is read: every word built at run time
//         in the argument list refuses (below), except a flag or override value that cannot split. Shell text is a linewise body (line by line), a
//         shebang or `[script]` body whose interpreter is a POSIX shell, a backtick and a
//         `shell()` call (run by `set shell`, `sh` by default).
//     (c) a `just` with no recipe token (bare, or only flags) runs `first` (the `[default]` recipe
//         or the first in the file): that recipe joins M and `first` joins G.
//   A word that merely mentions a recipe (`cargo test`, prose, a comment) is not a member.
//   Each member is its dump record minus `doc`; the digest is sha256 over canonical JSON (sorted
//   keys) of G and M keyed by name, so recipe order, comments and blank lines outside bodies, and
//   doc comments change nothing, while any byte of a member's body, parameters, attributes,
//   dependencies, quiet or private marker does.
//
// No closure, whole-file key stands (each with its reason): a top-level `import`/`mod` line (read
// from the text, because `import?` and `mod?` of an absent file dump as if they were not there) or
// a non-empty `modules`; no `just` on PATH, a failed dump, unparseable output; the recipe absent;
// in a member: any word built at run time (`$x`, `"$x"`, `${x}`, `$(…)`, backticks, `{{…}}`, a
// glob) among a just invocation's arguments, since `$args` can split into a second recipe and a
// quoted word's place is only as good as an arity argument (a flag or override value that cannot
// split stays: `--justfile "$f"`); `source`/`.` of any file; a flag that prints or lists the justfile (--list, --dump, --show,
// --summary, --evaluate, --variables, --groups, --choose, --usage, --explain, --json, --fmt,
// --edit, --check); just after `xargs` (its arguments arrive on stdin); `eval`; `sh -c`/`bash -c`
// with a script built at run time; an assignment whose value holds the word `just` (`J=just`,
// `J=$(command -v just)`, `cmd=(just x)`), since `$J x` would then run it; a shebang, `[script]`
// or `set shell` interpreter that is not a POSIX shell (python3, node) whose text holds the word
// `just` at all.
//
// Soundness, in short:
//   1. One `just <recipe>` run reads only: settings and assignments (all assignments are evaluated
//      at startup unless `set lazy`, so even an unused backtick runs; both are in G), exported and
//      unexported names (G), and the recipes it executes: the recipe, its dependencies, and what
//      its shell text runs.
//   2. A recipe's body is shell text (or a script). The only way that text runs another recipe of
//      this file is by executing the just program, and only (i) in its own text, which rule (b)
//      reads, refusing every shape that builds the command word or the recipe name at run time, or
//      (ii) through another program it starts, which is point 5.
//   3. Text outside M and G that can still change behaviour: `first`/`[default]` (only for a bare
//      run: rule c); recipe order (only through `first` and listings, both covered); doc comments
//      and `[group]`/`[doc]` (only through listings, `--explain` and `--usage`, which refuse; the
//      attributes stay in M anyway); duplicate recipes or variables (the dump holds the winner, and
//      the allow-duplicate settings are in G). Settings that change every recipe (`export`,
//      `positional-arguments`, `shell`, `dotenv-*`, `working-directory`, `fallback`, `lazy`,
//      `quiet`, `ignore-comments`, `tempdir`, `unstable`) are all in G.
//   4. No arity is trusted: a static word naming a recipe counts in any position, and a word built
//      at run time refuses wherever it stands, except as the value of a value-taking flag or an
//      override, where it names a file, a directory or a variable. A quoted `{{…}}` there is taken
//      as one word; an interpolated value carrying a double quote would break that (residual).
//   5. Programs a recipe starts can read or run this justfile too (berth_test.py runs `just test
//      mesh`; orchestrator tests read it). Those are reads of the justfile by the gate's code, and
//      the rest of the closure already owns them: the whole-tree read scope, a read set that names
//      `justfile`, a project rooted at `.`, or step inputs that list it. The shadow line therefore
//      says "would not re-key" only when none of those also holds the justfile (alsoKeyed), and
//      names which one does otherwise. Under `on` that remains the condition, and it is an
//      assumption the read audit does not enforce for non-Rust programs (a Python or shell script
//      a recipe starts that runs `just x` is not a named read today).
//   6. Residual, the reason `on` waits for a ruling: a command word taken from a variable this text
//      did not assign (`"$JUSTBIN" x` with JUSTBIN from the caller; gateChildEnv strips only
//      JUST_*), a `${X:-just}` default, and a program that runs just (point 5). `source`/`.` refuses. None is in the root justfile
//      today; the parse cannot exclude them.
//   7. `.env` contents (dotenv-load) and the just binary's behaviour beyond its version are outside
//      this digest, as they are outside the whole-file key; `just --version` is in G.

import { spawnSync } from 'child_process';
import { createHash } from 'crypto';
import { mkdtempSync, rmSync, statSync, writeFileSync } from 'fs';
import { tmpdir } from 'os';
import { dirname, join, posix, resolve } from 'path';
import picomatch from 'picomatch';
import { resolveBin } from './gate-evidence.mjs';
import { globCovers, readCovers } from './gate-input-audit.mjs';
import { literalImportClosure } from './gate-fence-scope.mjs';
import { auditedPrograms, bootstrapInventoryAt, cargoStepContracts, recipeContracts } from './gate-bootstrap-inventory.mjs';
import { catBlobs } from './fleet-roll-guard.mjs';
import { treeViewInventory } from './gate-tree-view.mjs';
import { pyLauncher, pythonEntries } from './gate-python.mjs';
import { tsGates, tsInventory, tsLauncher } from './gate-typescript.mjs';
import { declarationProblems, reviewedProbes } from './suite-env.mjs';
import { checkCarriedPackages, gitEnv, moduleStore, suiteInventory, treeEntries, treeLoaderDigest, verifyViewPackages } from './suite-inventory.mjs';

/** `GATE_RECIPE_KEY=shadow|off`, default shadow. There is deliberately no `on` yet. */
export function recipeKeyMode(env = process.env) {
  return (env.GATE_RECIPE_KEY || '').trim() === 'off' ? 'off' : 'shadow';
}

// Top-level dump fields that are not behaviour of a `just <recipe>` run: the source path, parse
// warnings, the module doc, the group list (derived from attributes), the module path, `first`
// (G gains it only through rule c), and the recipes themselves (M).
const NOT_BEHAVIOUR = new Set(['recipes', 'source', 'warnings', 'doc', 'groups', 'module_path', 'first']);
const SENTINEL = '\u0001';
const LISTS_JUSTFILE = new Set(['--list', '--dump', '--show', '--summary', '--evaluate', '--variables', '--groups',
  '--choose', '--usage', '--explain', '--json', '--fmt', '--edit', '--check']);
const TAKES_VALUE = new Set(['--alias-style', '--ceiling', '--chooser', '--color', '--command-color', '--cygpath',
  '--dotenv-command', '--dotenv-filename', '--dotenv-path', '--dump-format', '--evaluate-format', '--group',
  '--indentation', '--jobs', '--justfile', '--justfile-name', '--list-heading', '--list-prefix', '--shell',
  '--shell-arg', '--tempdir', '--timestamp-format', '--working-directory', '--completions']);
/**
 * The `just --version` lines whose nested name lookup and dump shape the recipe key has observed
 * and closed. Admission is by identity: nothing runs a candidate just at gate time to decide
 * whether to trust it. Admitting a version is a reviewed change to this list. Passing the just
 * admission probe (`JUST_PROBE_BIN=<binary> node --test genesis/orchestrator/just-admission.test.mjs`)
 * is necessary for that change and not sufficient: the probe compares a candidate's dump and this
 * module's closures with those 1.58.0 gave over its fixtures, and a review found dump shapes the
 * fixtures did not hold (backlog steward-device-arrival-open-items, row 178).
 * Admission compares only the version line. The binary hashes below are a record, not a check:
 * the release each admitted line was probed on (x86_64-unknown-linux-musl, verified against
 * upstream's SHA256SUMS on 2026-12-07), kept here until a tool manifest declares the binary itself:
 *   just 1.58.0  tarball 4a5cc2f53e6f0f8c59092a6cc38291eb729d46a7dd95d3ae582008881b84931d
 *                binary  3ad66571feae522db2cad31b9613bf21035b8a06d2738d6fc8fe6089856f2042
 */
export const ADMITTED_JUST = Object.freeze(['just 1.58.0']);
/** The first admitted version, the one the nested lookup was first observed on (kept for its readers). */
export const PINNED_JUST = ADMITTED_JUST[0];

/** Whether a closure's `global.just` part (the hash of a `just --version` line) is an admitted version. */
export function justAdmitted(globalJust) {
  return ADMITTED_JUST.some(version => sha(json(version)) === globalJust);
}

/** The reason and cure when the just on PATH is not an admitted one. */
export function justPinMismatch(version) {
  const admitted = ADMITTED_JUST.join(', ');
  return `just on PATH is ${version || 'of unknown version'}, not an admitted version (${admitted}) `
    + `(cure: put an admitted just first on PATH, or admit this one: run the just admission probe against it, `
    + `JUST_PROBE_BIN=<binary> node --test genesis/orchestrator/just-admission.test.mjs, then add its version line to ADMITTED_JUST)`;
}

const NO_RECIPE = new Set(['--command', '--clean', '--init', '--man', '--changelog', '--help', '--version', '--completions']);
const POSIX_SHELLS = new Set(['sh', 'bash', 'dash', 'zsh', 'ksh', 'mksh', 'ash', 'busybox']);
const RESERVED = new Set(['if', 'then', 'else', 'elif', 'fi', 'do', 'done', 'while', 'until', 'for', 'in', 'case', 'esac', '!', '{', '}', '[[', ']]']);
// The word `just`, not part of `justfile`, `just_executable`, `just-x` or `adjust`.
const JUST_WORD = /(?<![A-Za-z0-9_])just(?![A-Za-z0-9_.-])/;
const isJustCommand = token => /(^|\/)just$/.test(token.value);

const sha = text => createHash('sha256').update(text).digest('hex');
const basename = path => String(path).split('/').pop();

function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === 'object') {
    return Object.fromEntries(Object.keys(value).sort().map(key => [key, canonical(value[key])]));
  }
  return value;
}
const json = value => JSON.stringify(canonical(value));

function strings(value, out = []) {
  if (typeof value === 'string') out.push(value);
  else if (Array.isArray(value)) for (const item of value) strings(item, out);
  else if (value && typeof value === 'object') for (const item of Object.values(value)) strings(item, out);
  return out;
}

/** The command strings an expression runs: backticks (`evaluate`) and every string in a `shell()` call. */
function expressionCommands(value, out = []) {
  if (Array.isArray(value)) {
    if (value[0] === 'evaluate' && typeof value[1] === 'string') out.push(value[1]);
    else if (value[0] === 'call' && value[1] === 'shell') out.push(...strings(value.slice(2)));
    else for (const item of value) expressionCommands(item, out);
  } else if (value && typeof value === 'object') for (const item of Object.values(value)) expressionCommands(item, out);
  return out;
}

/** A body's lines as the shell sees them: interpolations become a dynamic marker, except just_executable(). */
function renderLines(body) {
  const interpolations = [];
  const lines = (body || []).map(line => line.map(fragment => {
    if (typeof fragment === 'string') return fragment;
    interpolations.push(fragment);
    const [expr] = Array.isArray(fragment) ? fragment : [fragment];
    return Array.isArray(expr) && expr.length === 2 && expr[0] === 'call' && expr[1] === 'just_executable' ? 'just' : SENTINEL;
  }).join(''));
  return { lines, interpolations };
}

/** `$(…)` and backtick substitutions wherever they sit, each as its own command text; the outer text keeps a marker. */
function substitutions(text) {
  const inner = [];
  let out = '';
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === '\\') { out += text.slice(i, i + 2); i++; continue; }
    if (c === '$' && text[i + 1] === '(') {
      let depth = 1;
      let j = i + 2;
      while (j < text.length && depth) { if (text[j] === '(') depth++; else if (text[j] === ')') depth--; j++; }
      inner.push(text.slice(i + 2, depth ? j : j - 1));
      out += SENTINEL;
      i = j - 1;
      continue;
    }
    if (c === '`') {
      const j = text.indexOf('`', i + 1);
      const end = j < 0 ? text.length : j;
      inner.push(text.slice(i + 1, end));
      out += SENTINEL;
      i = end;
      continue;
    }
    out += c;
  }
  return { text: out, inner };
}

/** Simple commands of shell text, each a list of `{ value, dynamic }` words, quotes removed. */
function simpleCommands(text) {
  const commands = [];
  let command = [];
  let token = null;
  let quote = null;
  const word = () => (token ??= { value: '', dynamic: false, splits: false });
  const end = () => { if (token) { command.push(token); token = null; } };
  const close = () => { end(); if (command.length) commands.push(command); command = []; };
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote === "'") {
      if (c === "'") quote = null;
      else { token.value += c; if (c === SENTINEL) token.dynamic = true; }
      continue;
    }
    if (quote === '"') {
      // "$@" and "${a[@]}" expand to many words even inside double quotes.
      if ((c === '$' && text[i + 1] === '@') || text.startsWith('[@]', i)) token.splits = true;
      if (c === '"') quote = null;
      else if (c === '\\' && i + 1 < text.length) token.value += text[++i];
      else { token.value += c; if (c === '$' || c === SENTINEL) token.dynamic = true; }
      continue;
    }
    if (c === '\\') {
      if (text[i + 1] === '\n') { i++; end(); continue; }
      word().value += text[++i] ?? '';
      continue;
    }
    if (c === "'" || c === '"') { word(); quote = c; continue; }
    if (c === '#' && !token) { while (i + 1 < text.length && text[i + 1] !== '\n') i++; continue; }
    if (/[;&|\n()]/.test(c)) { close(); continue; }
    if (/\s/.test(c)) { end(); continue; }
    word().value += c;
    // Outside quotes an expansion word-splits and a glob expands: neither has a bounded word count.
    if (/[$*?[\]{}~\u0001]/.test(c)) { token.dynamic = true; token.splits = true; }
  }
  close();
  return commands;
}

/** The value extent of each `NAME=` / `NAME+=` at a word start, for the assignment check. */
function assignedValues(text) {
  const values = [];
  const at = /(?<![^\s;&|(])[A-Za-z_][A-Za-z0-9_]*\+?=/g;
  for (const match of text.matchAll(at)) {
    let i = match.index + match[0].length;
    let value = '';
    while (i < text.length && !/[\s;&|]/.test(text[i])) {
      const c = text[i];
      const close = c === '"' ? '"' : c === "'" ? "'" : c === '(' ? ')' : null;
      if (close) {
        let depth = 1;
        let j = i + 1;
        while (j < text.length && depth) {
          if (close === ')' && text[j] === '(') depth++;
          else if (text[j] === close) depth--;
          j++;
        }
        value += text.slice(i, j);
        i = j;
      } else if (c === '$' && text[i + 1] === '(') {
        let depth = 1;
        let j = i + 2;
        while (j < text.length && depth) { if (text[j] === '(') depth++; else if (text[j] === ')') depth--; j++; }
        value += text.slice(i, j);
        i = j;
      } else { value += c; i++; }
    }
    values.push(value);
  }
  return values;
}

/**
 * just's argument grammar over one invocation's words: names, bare, or a refusal. Every word
 * built at run time refuses (a `$x` splits into any number of words, `"$@"` into many, and a
 * `{{…}}` value may carry quotes), except the value of a value-taking flag or a `K=V` override that
 * cannot split: those name a file, a directory or a variable, never a recipe position. No arity is
 * read, so a static word that names a recipe counts wherever it stands.
 */
function justArguments(words, ctx, snippet) {
  let sawRecipe = false;
  const value = word => (word.splits ? null : word);
  for (let i = 0; i < words.length; i++) {
    const word = words[i];
    const text = word.value;
    if (!word.dynamic && /^\d*[<>]/.test(text)) { if (/^\d*[<>]+&?$/.test(text)) i++; continue; }
    if (!word.dynamic && text === '--') continue;
    if (/^-./.test(text) && !/[$\u0001]/.test(text.split('=')[0]) && !word.splits) {
      const [flag] = text.split('=');
      const short = /^-[A-Za-z]+$/.test(text) ? text.slice(1) : '';
      if (LISTS_JUSTFILE.has(flag) || /[lse]/.test(short)) return `a member prints the justfile (${snippet})`;
      if (NO_RECIPE.has(flag) || short.includes('c')) return null;
      const takes = flag === '--set' ? (text.includes('=') ? 1 : 2)
        : (!text.includes('=') && (TAKES_VALUE.has(flag) || /[fdEF]$/.test(short)) ? 1 : 0);
      for (let k = 1; k <= takes; k++) {
        if (words[i + k] && !value(words[i + k])) return `an unquoted expansion where just reads a flag value (${snippet})`;
      }
      i += takes;
      continue;
    }
    if (!sawRecipe && /^[A-Za-z_][A-Za-z0-9_-]*=/.test(text)) {
      if (!value(word)) return `an unquoted expansion in a just override (${snippet})`;
      continue;
    }
    if (word.dynamic) return `a word built at run time in a just invocation, which may be or split into a recipe name (${snippet})`;
    const name = ctx.recipes[text] ? text : ctx.aliases[text]?.target;
    if (name && ctx.recipes[name]) ctx.names.add(name);
    sawRecipe = true;
  }
  if (!sawRecipe) ctx.bare = true;
  return null;
}

/** Shell text: every just invocation in it, its substitutions and its literal `sh -c` scripts. */
function shellText(text, ctx, depth = 0) {
  if (depth > 8) return 'shell text nested deeper than this parse follows';
  for (const value of assignedValues(text)) {
    // `out="$(just x)"` stores just's output, and its invocation is parsed below; a lookup
    // (`command -v just`, `which just`) or a literal stores the command itself.
    const stored = value.replace(/\$\(([^()]*)\)|`([^`]*)`/g, (_m, a, b) => {
      const inner = a ?? b;
      return /^\s*(command|which|type|whereis|echo|printf|realpath|readlink)\b/.test(inner) ? inner : '';
    });
    if (JUST_WORD.test(stored)) return `a variable holds the just command (${value.slice(0, 50)})`;
  }
  const { text: flat, inner } = substitutions(text);
  for (const piece of inner) {
    const refused = shellText(piece, ctx, depth + 1);
    if (refused) return refused;
  }
  for (const words of simpleCommands(flat)) {
    let first = 0;
    while (first < words.length && !words[first].dynamic && (RESERVED.has(words[first].value) || /^[A-Za-z_][A-Za-z0-9_]*\+?=/.test(words[first].value))) first++;
    const head = words[first];
    if (!head) continue;
    if (!head.dynamic && head.value === 'eval') return `a member runs eval (${words.map(w => w.value).join(' ').slice(0, 50)})`;
    // A sourced file's functions run in this shell and can start just under any name.
    if (head.value === 'source' || head.value === '.') return `a member sources a file (${words.map(w => w.value).join(' ').slice(0, 50)})`;
    if (!head.dynamic && POSIX_SHELLS.has(basename(head.value))) {
      let k = first + 1;
      while (k < words.length && /^[-+]/.test(words[k].value) && !/^-[A-Za-z]*c[A-Za-z]*$/.test(words[k].value)) k++;
      if (k < words.length && /^-[A-Za-z]*c[A-Za-z]*$/.test(words[k].value)) {
        const script = words[k + 1];
        if (!script) continue;
        if (script.dynamic) return `a shell runs a command string built at run time (${head.value} -c ${script.value.replace(/\u0001/g, '{{…}}').slice(0, 40)})`;
        const refused = shellText(script.value, ctx, depth + 1);
        if (refused) return refused;
        continue;
      }
    }
    const at = words.findIndex((word, index) => index >= first && isJustCommand(word));
    if (at < 0) continue;
    const snippet = words.slice(at).map(w => w.value).join(' ').slice(0, 60);
    if (words.slice(first, at).some(word => word.value === 'xargs')) return `xargs supplies just's arguments at run time (${snippet})`;
    const refused = justArguments(words.slice(at + 1), ctx, snippet);
    if (refused) return refused;
  }
  return null;
}

/** The interpreter a recipe body runs under, by basename. */
function interpreterOf(recipe, lines, settings) {
  const script = (recipe.attributes || []).find(attr => attr && typeof attr === 'object' && 'script' in attr);
  if (script) return basename(script.script?.command || settings?.script_interpreter?.command || 'sh');
  if (recipe.shebang) {
    const words = String(lines[0] || '').replace(/^#!/, '').trim().split(/\s+/);
    let i = 0;
    if (basename(words[0]) === 'env') {
      i = 1;
      while (i < words.length && (/^-/.test(words[i]) || /^[A-Za-z_]\w*=/.test(words[i]))) i++;
    }
    return basename(words[i] || 'sh');
  }
  return basename(settings?.shell?.command || 'sh');
}

/**
 * Every recipe one member's text can run: `{ names, bare }` or a refusal string. A body under a
 * non-POSIX interpreter is not parsed: it refuses when it holds the word `just` at all.
 */
// Just consumes at most one quiet and one ignore-error modifier, immediately at
// the start of the raw line. A quoted modifier or one in later shell argv is data.
const shellLine = line => line.replace(/^(?:@-?|-@?)/, '');
const asciiShellTrim = line => line.replace(/^[ \t]+|[ \t]+$/g, '');

function closedShellLine(line, reached, member) {
  // Keep the broad shell walker for finding inputs. Only a complete, ordinary
  // raw command can prove it has no other command, redirect or code expansion.
  if (/[^\t\x20-\x7e]/.test(line)) return false;
  const command = asciiShellTrim(shellLine(line));
  if (!command || command.startsWith('#')) return true;
  if (auditedLine(command, member)) return true;
  const just = /^just[ \t]+([A-Za-z0-9_][\w-]*)(?:[ \t]+[A-Za-z0-9_][\w-]*)*$/.exec(command);
  if (just) return reached.has(just[1]);
  return /^(?::|true|false|echo|printf)(?:[ \t]+(?:[\w./:@=+,%-]+|'[^'\\]*'|"[^"\\\x24\x60]*"))*$/.test(command);
}

function memberInvocations(recipe, ctx, settings) {
  const { lines, interpolations } = renderLines(recipe.body);
  const commands = [...expressionCommands({ ...recipe, body: undefined }), ...expressionCommands(interpolations)];
  const expressionShell = basename(settings?.shell?.command || 'sh');
  for (const command of commands) {
    if (!POSIX_SHELLS.has(expressionShell)) {
      if (JUST_WORD.test(command)) return `a ${expressionShell} expression holds the word just`;
      continue;
    }
    const refused = shellText(command, ctx);
    if (refused) return refused;
  }
  const interpreter = interpreterOf(recipe, lines, settings);
  const linewise = !recipe.shebang;
  const text = lines.join('\n');
  if (!POSIX_SHELLS.has(interpreter)) {
    return JUST_WORD.test(text) ? `a ${interpreter} recipe holds the word just (${recipe.name})` : null;
  }
  if (!linewise) return shellText(text, ctx);
  // A linewise recipe runs each logical line (backslash continuations joined) in its own shell,
  // after just strips the `@` and `-` prefixes.
  for (const line of text.replace(/\\\n/g, ' ').split('\n')) {
    const refused = shellText(shellLine(line), ctx);
    if (refused) return refused;
  }
  return null;
}

/** Whole-file key only: a top-level import or module line, whatever the dump reports. */
const IMPORT_OR_MOD = /^(?:import|mod)\??[ \t]/m;

function mentionPattern(names) {
  const sorted = [...names].sort((a, b) => b.length - a.length).map(name => name.replace(/[.*+?^${}()|[\]\\-]/g, '\\$&'));
  return sorted.length ? new RegExp(`(?<![A-Za-z0-9_-])(?:${sorted.join('|')})(?![A-Za-z0-9_-])`, 'g') : null;
}

// The audited checker imports only node:fs and node:path. Its three flat JSON walks
// parse candidate data; the schema enum selects allowed values and is machinery.
// A source change requires a new review before these lookup declarations can certify it.
const REACH_PROGRAM = 'genesis/seeder/scripts/check-reach-drift.mjs';
const REACH_SHA256 = '59736648288b9646e2edcfa19ad93e80cf30cc85a1d6719948c632333cda8fa0';
const REACH_SCHEMA = 'elohim/sdk/schemas/v1/enums/reach.schema.json';
const REACH_DIRS = ['genesis/data/account-packages', 'genesis/data/lamad/content', 'genesis/data/lamad/paths'];
// This checker reads candidate JSON and generated/source Rust as text; it executes none
// of it. The checked script reads exactly these locator fields. Accept only the reviewed
// target family for each; a newly introduced family needs its own source review.
const DNA_PROGRAM = 'elohim/sdk/schemas/scripts/check-dna.mjs';
const DNA_SHA256 = 'f2c1f82eeeae4eb49f1075cf837cd1de72c521b2155c53ba426a4b130dfc3a85';
const DNA_MANIFEST = 'elohim/holochain/dna/build-manifest.json';
const DNA_ENUMS = 'elohim/sdk/schemas/v1/enums';
const DNA_RUST = 'elohim/holochain/dna/elohim/zomes/content_store_integrity/src/';
const DNA_DOMAINS = ['imagodei', 'lamad', 'infrastructure', 'mishpat'];
const AUDITED_NODE_LINES = new Map([REACH_PROGRAM, DNA_PROGRAM].map(path => ['node ' + path, path]));
// Audited native gates have one command: gate-steps.sh dispatches literal
// fmt, cargo-lint.mjs and test argv. The local justfiles are pinned whole.
// The shared root file binds each raw Just body (including expressions),
// keeping unrelated recipes independent. No shell expansion is inferred.
// Device PATH supplies bash, env, node and cargo. Cargo's cwd and ancestry
// are checked even where the manifest names a pool alias as its workspace.
const STEP_GATES = new Map(Object.entries(cargoStepContracts()).map(([project, pin]) => {
  const local = Boolean(pin.fileSha256);
  const file = local ? pin.dir + '/justfile' : 'justfile';
  const recipe = local ? 'gate' : '_gate-' + project;
  const binding = { file, recipe, project, kind: local ? 'just' : 'root-just', dir: pin.dir,
    manifest: pin.manifest, workspace: pin.workspace };
  return [file + '#' + recipe, { binding, ...pin }];
}));
const STEP_PROGRAMS = ['genesis/orchestrator/gate-steps.sh', 'genesis/orchestrator/cargo-lint.mjs'];

// This binds only the launcher. The suite constructs its test argv from the list at runtime.
// Keep it out of AUDITED_NODE_LINES until the complete dispatch and lookups are covered.
const NAMED_SUITE = {
  path: 'genesis/orchestrator/suite-run.mjs',
  list: 'genesis/orchestrator/suite-reads.json',
  binding: {
    file: 'genesis/orchestrator/justfile', recipe: 'gate', line: 'node suite-run.mjs named',
    manifest: 'genesis/orchestrator/build-manifest.json', project: 'orchestrator', kind: 'just', dir: 'genesis/orchestrator',
  },
};

const TREE_PACKAGE = 'genesis/orchestrator/package.json';
const TREE_SCRIPT = `#!/usr/bin/env bash
set -euo pipefail
if [[ -z "\${EPR_BIN:-}" ]]; then
  : "\${CARGO_TARGET_DIR:?EPR_BIN absent: run just gate orchestrator-tree to resolve its native cargo slot}"
  cargo build --manifest-path ../../elohim/eprfs/Cargo.toml --locked -p elohim-epr-cli --bin epr
  export EPR_BIN="$CARGO_TARGET_DIR/debug/epr"
fi
pnpm run test:tree`;
const DIRECT_TREE = 'genesis/orchestrator/suite-run.mjs#tree';
const DIRECT_TREE_SCRIPT = TREE_SCRIPT.replace('pnpm run test:tree', `if [[ "\${GATE_TREE_CARRIED:-}" == 1 ]]; then
  exec node gate-tree-view.mjs
fi
node suite-run.mjs tree`);
const BERTH_TEST = 'genesis/agentic/berth_test.py';
const PY_LIB = '.claude/scripts/_lib';
const HARVEST_SCRIPT = '.claude/scripts/ci-harvest.py';
const HARVEST_LOOP = `#!/usr/bin/env bash
set -euo pipefail
for suite in ../../.claude/scripts/_lib/__tests__/ci_harvest_*_test.py; do
  python3 "$suite"
done`;

// Both the named fixture and the tree lint recipe invoke this script. Its
// optional local CPS check runs before any network probe, via python3 "$HOOK".
const JENKINS_LINT = 'genesis/orchestrator/scripts/lint-jenkinsfiles-fast.sh';
const CPS_HOOK = '.claude/hooks/jenkinsfile-method-size.py';
// These fixtures run extracted hook sections or the whole copied hook.
// Only the full-hook fixtures also copy and invoke the range helper.
const PRE_PUSH = '.husky/pre-push.bash';
const PUSH_RANGE = 'genesis/orchestrator/push-changed-files.sh';
const NESTED_SHELLS = new Map([
  ['genesis/orchestrator/attested-list.test.mjs', [PRE_PUSH]],
  ['genesis/orchestrator/landing-checks.test.mjs', [PRE_PUSH]],
  ['genesis/orchestrator/cargo-affected.test.mjs', ['genesis/orchestrator/run-local-gate.sh']],
  ['genesis/orchestrator/ark-deliver.test.mjs', ['genesis/orchestrator/ark-deliver.sh']],
  ['genesis/orchestrator/brit-helper.test.mjs', ['genesis/orchestrator/scripts/brit-helper.sh']],
  ['genesis/orchestrator/doorway-gate-observation.test.mjs', [
    'genesis/orchestrator/scripts/doorway-gate-observation.sh', 'genesis/orchestrator/scripts/gate-tools.sh',
  ]],
  // The test resolves the reader via import.meta.url and also launches it through Bash.
  ['genesis/orchestrator/runner-gate-keys.test.mjs', [
    'scripts/ci/runner-gate-keys.sh', 'genesis/orchestrator/scripts/runner-gate-keys.mjs',
  ]],
  ...['berth', 'carry', 'gate-live', 'head-landing', 'landing', 'ra-strays', 'read-shadow', 'reading', 'submodules']
    .map(name => ['genesis/orchestrator/prepush-' + name + '.test.mjs', [PRE_PUSH]]),
  ['genesis/orchestrator/prepush-self.test.mjs', [PRE_PUSH, PUSH_RANGE]],
  ['genesis/orchestrator/read-select-hook.test.mjs', [PRE_PUSH, PUSH_RANGE]],
  ['genesis/orchestrator/push-changed-files.test.mjs', [PUSH_RANGE]],
  ...['build-compute-worker', 'publish-compute-worker', 'capture-compute-worker-grant']
    .map(name => ['scripts/ci/' + name + '.test.mjs', ['scripts/ci/' + name + '.sh']]),
  ['genesis/orchestrator/lint-jenkinsfiles-fast.test.mjs', [JENKINS_LINT, CPS_HOOK]],
]);

// Feed suite-run's file operands to the ordinary import walk. A declared data
// read alone does not establish execution. Keep known inputs even on a bad row.
function suitePrograms(text, paths, suiteEntries, unresolved, side, reviewedDispatch, staged = false) {
  let suite;
  try { suite = JSON.parse(text); } catch { /* keep walking the other programs */ }
  const groups = suite?.groups;
  if (!Array.isArray(groups)) {
    unresolved.add(`${side} suite list unreadable`);
    return;
  }
  // The runner executes these probes before dispatch, even if no test file names
  // their program. Never execute a probe while inspecting another commit.
  const tools = side === 'tree' ? suite.treeTools : suite.tools;
  if (!Array.isArray(tools)) unresolved.add(`${side} suite tool probes unreadable`);
  else if (!reviewedProbes(side, tools)) {
    unresolved.add(side + ' suite probe list differs from the reviewed argv');
  }
  for (const argv of Array.isArray(tools) ? tools : []) {
    if (!Array.isArray(argv) || !argv[0] || !argv.every(word => typeof word === 'string')) {
      unresolved.add(`${side} suite probe argv unreadable`);
      continue;
    }
    const [command, operand] = argv;
    const interpreter = ['node', 'python3', 'bash', 'sh'].includes(posix.basename(command));
    const operands = [command.includes('/') && command, interpreter && operand && !operand.startsWith('-') && operand];
    for (const program of operands) {
      if (!program || posix.isAbsolute(program) || !/^[\w./-]+$/.test(program)) continue;
      const path = posix.join(NAMED_SUITE.binding.dir, program);
      if (leavesTree(path) || traversesParentAfterDirectory(program)) unresolved.add(`${side} suite probe outside checkout`);
      else paths.add(path);
    }
  }
  if (side === 'tree') {
    for (const why of declarationProblems(suite.treeEnv)) unresolved.add('tree suite environment: ' + why);
  } else if (suite.modules && typeof suite.modules === 'object' && !Array.isArray(suite.modules)) {
    // verifyViewPackages checks the installed closure against the committed lock.
    paths.add('pnpm-lock.yaml');
    if (!reviewedDispatch) unresolved.add('named suite installed package closure remains unaudited');
    for (const dir of Object.keys(suite.modules)) {
      if (dir === '.' || /^[\w-]+(?:\/[\w.-]+)*$/.test(dir) && !dir.split('/').some(part => part === '..' || part === '.')) {
        paths.add(posix.join(dir, 'package.json'));
      } else unresolved.add('unsupported suite package directory: ' + JSON.stringify(dir));
    }
  }
  for (const group of groups) {
    if (!Array.isArray(group?.files)) {
      unresolved.add(`${side} suite group unreadable`);
      continue;
    }
    for (const entry of group.files) {
      const tree = side === 'tree';
      if (Boolean(entry?.tree) !== tree) continue;
      const file = entry?.file;
      if (group.runner !== 'node' && !(tree && ['bash', 'node-tsx'].includes(group.runner))) unresolved.add(`unsupported ${side} suite runner: ` + JSON.stringify(group.runner));
      const suffix = group.runner === 'bash' && tree ? /\.test\.sh$/ :
        group.runner === 'node-tsx' && tree ? /\.test\.(?:mjs|ts)$/ : /\.test\.mjs$/;
      const path = typeof file === 'string' && /^[\w.][\w./-]+$/.test(file) && suffix.test(file)
        ? posix.join(NAMED_SUITE.binding.dir, file) : null;
      if (!path || leavesTree(path)) {
        unresolved.add(`unsupported ${side} suite operand: ` + JSON.stringify(file));
        continue;
      }
      paths.add(path);
      suiteEntries.add(path);
      if (tree && group.runner === 'node-tsx') {
        // treeLoaderDigest resolves tsx from the repository root.
        paths.add('package.json');
        paths.add('pnpm-lock.yaml');
        if (!reviewedDispatch) unresolved.add('tree suite installed tsx closure remains unaudited');
      }
      if (!tree && !Array.isArray(entry.reads)) unresolved.add(`${file}: missing named suite reads`);
      const programs = NESTED_SHELLS.get(path);
      if (!programs) continue;
      for (const program of programs) {
        paths.add(program);
        if (!tree && (!Array.isArray(entry.reads) || !entry.reads.includes(program))) {
          unresolved.add(`${file}: missing declared read of ${program}`);
        }
      }
      if (!reviewedDispatch || (tree && !staged)) unresolved.add(`${file}: nested shell execution remains unaudited`);
    }
  }
}

// H3: a recipe line that runs one repository script under a declared contract
// (gate-bootstrap-inventory.json `recipes`). It binds only in the recipe the contract names; the
// script's bytes, everything it runs and how each is resolved are checked against the contract.
const CONTRACTS = recipeContracts();
const PROGRAMS = auditedPrograms();
const CONTRACT_LINES = new Map(Object.entries(CONTRACTS).filter(([, contract]) => contract.binding?.line && !contract.binding.member)
  .map(([path, contract]) => [contract.binding.line, { path, recipe: contract.binding.recipe }]));
const auditedLine = (command, member) => AUDITED_NODE_LINES.get(command)
  ?? (CONTRACT_LINES.get(command)?.recipe === member ? CONTRACT_LINES.get(command).path : undefined);
const JUSTFILE_MARKER = '@JUSTFILE@';
const relativeToJustfile = value => value.startsWith(JUSTFILE_MARKER + '/') ? value.slice(JUSTFILE_MARKER.length + 1) : value;
const leavesTree = path => path === '..' || path.startsWith('../');

// gate-steps.sh runs each literal `name -- argv` separately from the same working directory.
// Preserve argv boundaries so an option on one step cannot redirect another step's inputs.
function programCommands(words, justDir) {
  const [head, script] = words;
  if (head.value !== 'bash' || !script || script.dynamic ||
      posix.join(justDir, relativeToJustfile(script.value)) !== 'genesis/orchestrator/gate-steps.sh') return [words];
  const wrapper = words.slice(0, 2);
  const commands = [wrapper];
  let start = 2;
  while (start < words.length) {
    const [name, separator] = words.slice(start, start + 2);
    if (name.dynamic || !/^[\w-]+$/.test(name.value) || separator?.value !== '--') return [wrapper];
    let end = start + 2;
    while (end < words.length && words[end].value !== ':::') end++;
    const argv = words.slice(start + 2, end);
    if (!argv.length || end === words.length - 1) return [wrapper];
    // A splitting expansion can introduce another :::. Earlier literal steps still name
    // their programs; stop before treating anything beyond this step as a known argv.
    const split = argv.findIndex(w => w.splits);
    if (split !== -1) {
      commands.push(argv.slice(0, split + 1));
      return commands;
    }
    commands.push(argv);
    start = end + 1;
  }
  return commands;
}

function traversesParentAfterDirectory(path) {
  const parts = path.split('/').filter(part => part && part !== '.');
  const firstDirectory = parts.findIndex(part => part !== '..');
  return firstDirectory >= 0 && parts.slice(firstDirectory + 1).includes('..');
}

const interpretsScript = word => /^(?:node|python3?|sh|bash|tsx)$/.test(word.value);
const startsScript = argv => interpretsScript(argv[0]) && argv[1]?.dynamic === false && !argv[1].value.startsWith('-');

// Locate the program, not a word in its arguments. Literal shell forwarding has the same
// command position; a launcher with unsupported options does not have a known directory.
function programScope(words) {
  const [launcher, option, classpath, main, script] = words;
  if (launcher.value === 'java' && option?.value === '-cp' && main?.value === 'groovy.ui.GroovyMain') {
    // A quoted lib/* is one word for the JVM to expand. Its contents and the script's
    // internals remain unresolved. Everything after the script is data supplied to it.
    const literal = !classpath.dynamic && /^[\w./][\w./-]*(?:\/\*)?$/.test(classpath.value) &&
      script && !script.dynamic && script.value.endsWith('.groovy');
    return { argv: literal ? [script] : [], dir: '.', groovyScript: literal };
  }
  let index = 0;
  const at = () => words[index]?.value;
  if (at() !== 'pnpm' && !words.slice(1).some(w => w.value === 'pnpm')) return { argv: words, dir: '.' };
  while (/^[A-Za-z_]\w*=/.test(at()) || ['command', 'exec', 'env'].includes(at())) {
    index++;
    if (at() === '--') index++;
    if (at()?.startsWith('-')) return null;
  }
  if (!words[index] || words[index].dynamic) return null;
  if (at() !== 'pnpm') {
    // An executable can receive "pnpm ..." as data; the trailing words cannot describe a
    // pnpm working directory. Keep its own program and explicitly named interpreter script.
    const outer = words.slice(index);
    return { argv: outer.slice(0, startsScript(outer) ? 2 : 1), dir: '.' };
  }
  // Only these literal pnpm prefixes establish its child's cwd. Filters (including -F and
  // --filter-prod), recursive commands, unknown options and expansions can select workspaces.
  const tail = words.slice(index + 1);
  let dir = '.', exec = 0;
  if (tail[0]?.value === '--dir' || tail[0]?.value === '-C') {
    if (tail[1]?.dynamic) return null;
    dir = tail[1]?.value;
    exec = 2;
  } else if (tail[0]?.value.startsWith('--dir=')) {
    if (tail[0].dynamic) return null;
    dir = tail[0].value.slice('--dir='.length);
    exec = 1;
  }
  if (!dir || dir.startsWith('-') || tail[exec]?.value !== 'exec') return null;
  dir = relativeToJustfile(dir);
  if (posix.isAbsolute(dir) || !/^[\w./-]+$/.test(dir) || traversesParentAfterDirectory(dir)) return null;
  const argv = tail.slice(exec + 1);
  if (!argv.length || argv[0].dynamic || argv[0].value.startsWith('-')) return null;

  // Once an interpreter has its script, following options belong to that script. The
  // interpreter's explicit first operand is still an input regardless of those arguments.
  if (startsScript(argv)) return { argv: argv.slice(0, 2), dir };
  if (argv[0].value === 'vitest' && argv[1]?.value === 'run' &&
      argv.slice(2).every(w => !w.dynamic && !w.value.startsWith('-'))) return { argv, dir };
  // For another executable only the program word has a known role. echo, for example,
  // prints a path-looking argument without reading its contents.
  return { argv: argv.slice(0, 1), dir };
}

// Record the files named by the recipe members the row-141 walk reached. Shell
// syntax and program internals outside the supported vocabulary retain an explicit
// unknown. A partial set can establish a change, never equality of execution roots.
// Follow literal pnpm script dispatch in a linewise shell. Only a leading,
// successful cd establishes a different cwd for the remaining commands on that line.
function namedPackageScripts(lines, justDir) {
  const found = [];
  const simple = /^[\w./:-]+$/;
  for (const line of lines.join('\n').replace(/\\\n/g, ' ').split('\n')) {
    let dir = justDir;
    const segments = asciiShellTrim(shellLine(line)).split(/\s+&&\s+/);
    for (const [index, segment] of segments.entries()) {
      const words = segment.trim().split(/\s+/);
      if (words[0] === 'cd') {
        if (index || words.length !== 2 || !simple.test(words[1]) || posix.isAbsolute(words[1]) ||
            traversesParentAfterDirectory(words[1])) break;
        dir = posix.join(dir, words[1]);
        if (leavesTree(dir)) break;
        continue;
      }
      if (words[0] !== 'pnpm') break;
      let packageDir = dir;
      if (['--dir', '-C'].includes(words[1])) {
        const target = words[2];
        if (!target || !simple.test(target) || posix.isAbsolute(target) || traversesParentAfterDirectory(target)) break;
        packageDir = posix.join(dir, target);
        if (leavesTree(packageDir)) break;
        words.splice(1, 2);
      }
      // pnpm run explicitly names the script. The three standard lifecycle
      // entries also appear in this repository without the word "run".
      const name = words[1] === 'run' ? words[2] : ['test', 'build', 'start'].includes(words[1]) ? words[1] : null;
      if (!name || !/^[\w:-]+$/.test(name)) continue;
      found.push([posix.join(packageDir, 'package.json'), name]);
    }
  }
  return found;
}

function memberPrograms(dump, reached, file, source) {
  let steps;
  const justDir = dirname(file);
  const paths = new Set();
  const packages = [];
  const bindings = new Set();
  const unresolved = new Set();
  let usesRootSubstitution = false;
  let nestedJust = false;
  const isDirectory = expr => Array.isArray(expr) && expr.length === 2 &&
    expr[0] === 'call' && expr[1] === 'justfile_directory';
  // Just evaluates defaults and dependency arguments before running the shell.
  // A call such as read() can depend on a file even when every body is literal.
  function literalExpression(expr, seen = new Set()) {
    if (typeof expr === 'string') return expr;
    if (isDirectory(expr)) return JUSTFILE_MARKER;
    if (expr?.[0] === 'variable' && expr.length === 2 && !seen.has(expr[1])) {
      return literalExpression(dump.assignments?.[expr[1]]?.value, new Set([...seen, expr[1]]));
    }
    if (expr?.[0] === 'join' && expr.length === 3) {
      const left = literalExpression(expr[1], seen);
      const right = literalExpression(expr[2], seen);
      if (left && right && /^[\w./-]+$/.test(right) && !posix.isAbsolute(right) && !right.split('/').includes('..')) return left + '/' + right;
    }
    return null;
  }
  const externalExpression = value => value != null && literalExpression(value) === null;
  // The error and settings gates export an empty RUSTFLAGS, then use
  // gate-steps to run three local Just recipes. Bind the whole file including
  // those children and keep the nested Just PATH and name checks below.
  const local = STEP_GATES.get(file + '#gate');
  const nested = local?.nested && sha(source) === local.fileSha256 && reached.size === 4 &&
    ['gate', 'fmt-check', 'clippy', 'test'].every(name => reached.has(name)) &&
    Object.keys(dump.assignments || {}).length === 1 &&
    dump.assignments.RUSTFLAGS?.export && dump.assignments.RUSTFLAGS.value === '';
  if (!nested && Object.values(dump.assignments || {}).some(assignment => assignment.export || externalExpression(assignment.value))) {
    unresolved.add('justfile assignment has unresolved inputs');
  }
  // A configured interpreter, working directory or dotenv source can resolve
  // files outside this walk, even for a literal body. Treat new settings the
  // same way until the inventory can account for them.
  const customSetting = Object.entries(dump.settings || {}).find(([, value]) =>
    Array.isArray(value) ? value.length > 0 : Boolean(value));
  if (customSetting) unresolved.add(`justfile setting ${customSetting[0]}`);
  for (const name of reached) {
    const member = dump.recipes[name];
    if ((member.parameters || []).some(param => param.export || externalExpression(param.default) || externalExpression(param.value)) ||
        (member.dependencies || []).some(dep => externalExpression(dep.star) || (dep.arguments || []).some(externalExpression))) {
      unresolved.add(name);
    }
    if (nested && name !== 'gate') continue;
    const gate = STEP_GATES.get(file + '#' + name);
    if (gate && (gate.nested ? nested : reached.size === 1) && !customSetting && !member.shebang && !member.attributes?.length &&
        !member.dependencies?.length && !member.parameters?.length && !dump.unexports?.length &&
        (gate.fileSha256 ? sha(source) === gate.fileSha256 : sha(json(member.body)) === gate.bodySha256)) {
      steps = gate;
      nestedJust = Boolean(gate.nested);
      usesRootSubstitution = Boolean(gate.bodySha256);
      for (const path of STEP_PROGRAMS) paths.add(posix.relative(justDir, path));
      continue;
    }
    const lines = member.body.map(line => line.map(part => {
      if (typeof part === 'string') return part;
      const [expr] = part;
      const literal = literalExpression(expr);
      if (literal?.startsWith(JUSTFILE_MARKER)) return literal;
      return SENTINEL;
    }).join(''));
    const text = lines.join('\n');
    usesRootSubstitution ||= text.includes(JUSTFILE_MARKER);
    if (file === NAMED_SUITE.binding.file && name === 'test-suite-tree' && member.shebang &&
        !customSetting && !member.attributes?.length && !member.parameters?.length &&
        !member.dependencies?.length && !dump.unexports?.length && text === DIRECT_TREE_SCRIPT &&
        member.body.every(line => line.length === 1 && typeof line[0] === 'string')) {
      bindings.add(DIRECT_TREE);
      paths.add('gate-tree-view.mjs');
      for (const path of ['suite-run.mjs', 'suite-reads.json']) paths.add(path);
      continue;
    }
    if (member.shebang || member.attributes?.length) unresolved.add(name);
    // In a script body or heredoc a command-shaped line can be data for another program.
    const plainShell = !member.shebang && !member.attributes?.length && !dump.settings?.shell && !text.includes('<<');
    // Only these exact launches establish the cwd and argv. Keep the ordinary
    // unresolved-command diagnostics until Python and child lookups are audited.
    if (file === NAMED_SUITE.binding.file && !customSetting && !member.attributes?.length &&
        !member.parameters?.length && !member.dependencies?.length &&
        member.body.every(line => line.length === 1 && typeof line[0] === 'string')) {
      // A recipe member is bound only when its whole body is one fixed command.
      const launcher = 'genesis/orchestrator/gate-groovy.mjs';
      const binding = CONTRACTS[launcher].binding;
      if (plainShell && name === binding.member && text === binding.line) {
        bindings.add(launcher);
        paths.add('gate-groovy.mjs');
        continue;
      }
      const side = name === 'lint' ? 'lint' : name.slice(5);
      if (plainShell && ['lint', 'test-berth', 'test-harvest'].includes(name) &&
          text === 'node gate-python.mjs ' + side && !dump.unexports?.length) {
        paths.add('gate-python.mjs');
        bindings.add(pyLauncher + '#' + side);
        continue;
      }
      if (name === 'test-berth' && plainShell && text === 'cd ../.. && python3 -m unittest genesis/agentic/berth_test.py') {
        bindings.add(BERTH_TEST);
      }
      if (name === 'test-suite-tree' && member.shebang && text === TREE_SCRIPT) {
        bindings.add(TREE_PACKAGE);
        packages.push([TREE_PACKAGE, 'test:tree']);
        unresolved.add('test-suite-tree: Cargo, EPR_BIN and package environment remain unaudited');
      }
      if (name === 'test-baseline-recovery' && plainShell &&
          text === "java -cp 'node_modules/npm-groovy-lint/lib/java/groovy/lib/*' groovy.ui.GroovyMain baseline-recovery-test.groovy") {
        bindings.add('genesis/orchestrator/baseline-recovery-test.groovy');
      }
      if (name === 'test-harvest' && member.shebang && text === HARVEST_LOOP) bindings.add(HARVEST_SCRIPT);
    }
    if (file === NAMED_SUITE.binding.file && name === NAMED_SUITE.binding.recipe && reached.size === 1 &&
        plainShell && !customSetting && !member.parameters?.length && !member.dependencies?.length &&
        member.body.length === 1 && member.body[0].length === 1 && member.body[0][0] === NAMED_SUITE.binding.line) {
      bindings.add(NAMED_SUITE.path);
      for (const path of ['suite-run.mjs', 'suite-reads.json', 'suite-skips.mjs']) paths.add(path);
      continue;
    }
    const tsGate = tsGates.find(row => row.file === file && row.recipe === name);
    if (tsGate && reached.size === 1 && plainShell && !customSetting && !dump.unexports?.length &&
        !member.parameters?.length && !member.dependencies?.length && member.body.length === 1 &&
        member.body[0].length === 1 && member.body[0][0] === tsGate.line) {
      bindings.add(tsLauncher);
      paths.add(posix.relative(justDir, tsLauncher));
      continue;
    }
    // An audited dispatcher only applies to a whole line in the ordinary shell,
    // from the same cwd and with the exact argv. Quoted/displayed or wrapped commands do not bind.
    if (plainShell && lines.some(line => !closedShellLine(line, reached, name))) unresolved.add(`${name}: unsupported shell syntax`);
    const boundLines = new Set(plainShell && justDir === '.' && !lines.some(line => line.endsWith('\\'))
      ? lines.filter(line => auditedLine(asciiShellTrim(shellLine(line)), name)) : []);
    for (const line of boundLines) {
      const program = auditedLine(asciiShellTrim(shellLine(line)), name);
      bindings.add(program);
      paths.add(program);
    }
    if (plainShell) packages.push(...namedPackageScripts(lines, justDir));
    const otherText = lines.filter(line => !boundLines.has(line)).join('\n');
    const joined = otherText.replace(/\\\n/g, ' ');
    const scripts = plainShell ? joined.split('\n').map(shellLine) : [joined];
    const statements = scripts.flatMap(script => {
      const changesDirectory = /\b(?:cd|pushd|popd)\s/.test(script) || Boolean(dump.settings?.working_directory);
      return simpleCommands(script).map(words => ({ words, changesDirectory }));
    });
    for (const { words, changesDirectory } of statements) {
      const [head] = words;
      const command = head.value;
      nestedJust ||= command === 'just';
      // Only simple builtin statements and a literal call to another reached
      // recipe have no unknown executable, substitution or sourced file.
      if (!([':', 'echo', 'printf', 'true', 'false'].includes(command) &&
            words.every(w => !w.dynamic && !/[<>`]/.test(w.value))) &&
          !(command === 'just' && words.length >= 2 && reached.has(words[1].value) &&
            words.slice(1).every(w => !w.dynamic && /^[A-Za-z0-9_][A-Za-z0-9_-]*$/.test(w.value)))) {
        unresolved.add(`${name}: unresolved command ${command.replaceAll(SENTINEL, '{{…}}')}`);
      }
      if ([':', 'echo', 'printf', 'true', 'false'].includes(command)) continue;
      for (const commandWords of programCommands(words, justDir)) {
        const scope = programScope(commandWords);
        if (!scope || (scope.groovyScript && !plainShell)) continue;
        const [program] = scope.argv;
        for (const [index, { value, dynamic }] of scope.argv.entries()) {
          if (dynamic || !value || value.startsWith('-')) continue;
          const anchored = value.startsWith(JUSTFILE_MARKER + '/');
          const lexical = relativeToJustfile(value).replace(/^\.\//, '');
          if (!/^[\w.][\w./-]*$/.test(lexical)) continue;
          if (scope.groovyScript) {
            if (traversesParentAfterDirectory(lexical)) continue;
          } else {
            const interpreterOperand = index === 1 && interpretsScript(program);
            if (!value.includes('/') && !interpreterOperand) continue;
            if (lexical.endsWith('.groovy') && index > 0 && !interpreterOperand) continue;
            if (!/\.(?:[cm]?[jt]s|mts|cts|sh|bash|py|rb|pl)$/.test(lexical) &&
                !(value.includes('/') && (anchored || program.value === value))) continue;
          }
          const path = posix.join(anchored ? '.' : scope.dir, lexical);
          if (traversesParentAfterDirectory(lexical) || leavesTree(posix.join(justDir, path)) ||
              (scope.dir !== '.' && !anchored && lexical.split('/').includes('..')) ||
              (!anchored && changesDirectory)) {
            unresolved.add(name);
          } else {
            paths.add(path);
          }
        }
      }
    }
    if (/`|\$\(|[<>]|\u0001/.test(text)) unresolved.add(name);
  }
  return { ...(steps && { steps }), paths: [...paths].sort(), packages, bindings: [...bindings].sort(), usesRootSubstitution, nestedJust, unresolved: [...unresolved].sort() };
}

/**
 * The closure of `recipe` over a parsed dump: `{ digest, members, global }` (each a sha256 per
 * part, for naming what changed) or `{ why }`. `mentions: true` is for analysis only (the shadow
 * line never passes it): it adds the earlier, broader rule, every whole-word mention of a recipe
 * name in any string a member holds.
 */
export function closureOfDump(dump, text, recipe, { justVersion = null, mentions = false, file = 'justfile' } = {}) {
  if (IMPORT_OR_MOD.test(text) || Object.keys(dump.modules || {}).length > 0) return { why: 'the justfile has an import or module' };
  const recipes = dump.recipes || {};
  const aliases = dump.aliases || {};
  if (!recipes[recipe]) return { why: `recipe ${recipe} not found` };
  const settings = dump.settings || {};
  const global = Object.fromEntries(Object.entries(dump).filter(([key]) => !NOT_BEHAVIOUR.has(key)));
  global.just = justVersion;
  const pattern = mentions ? mentionPattern([...Object.keys(recipes), ...Object.keys(aliases)]) : null;
  const reached = new Set();
  const todo = [];
  const add = name => {
    if (name && recipes[name] && !reached.has(name)) { reached.add(name); todo.push(name); }
  };
  add(recipe);
  const ctx = { recipes, aliases, names: new Set(), bare: false };
  // Assignments run at startup for every recipe: their backticks and shell() calls seed M.
  const expressionShell = basename(settings.shell?.command || 'sh');
  for (const command of expressionCommands({ assignments: global.assignments })) {
    const refused = POSIX_SHELLS.has(expressionShell)
      ? shellText(command, ctx)
      : (JUST_WORD.test(command) ? `a ${expressionShell} assignment holds the word just` : null);
    if (refused) return { why: refused };
  }
  while (true) {
    for (const name of ctx.names) add(name);
    if (ctx.bare) add(dump.first);
    const next = todo.pop();
    if (next === undefined) break;
    const member = recipes[next];
    const refused = memberInvocations(member, ctx, settings);
    if (refused) return { why: refused };
    for (const dep of member.dependencies || []) {
      // A dependency the dump does not hold cannot be closed: a valid justfile never names one, so
      // its absence means the dump is not the justfile just runs. Refuse rather than drop it.
      if (!recipes[dep.recipe]) return { why: `recipe ${next} depends on ${dep.recipe}, which the dump does not hold` };
      add(dep.recipe);
    }
    if (pattern) {
      const { doc: _doc, ...rest } = member;
      for (const piece of strings(rest)) for (const m of piece.matchAll(pattern)) add(recipes[m[0]] ? m[0] : aliases[m[0]]?.target);
    }
  }
  if (ctx.bare) global.first = dump.first ?? null;
  const members = Object.fromEntries([...reached].sort().map(name => {
    const { doc: _doc, ...record } = recipes[name];
    return [name, sha(json(record))];
  }));
  const parts = Object.fromEntries(Object.keys(global).sort().map(key => [key, sha(json(global[key]))]));
  // `justVersion` is the raw `just --version` line, for messages only; the digest keys on its hash.
  const programs = memberPrograms(dump, reached, file, text);
  // Not part of the digest (the unexports are, in G); read by the nested-Just lookup check.
  if ((dump.unexports || []).includes('PATH')) programs.unexportsPath = true;
  return { digest: sha(json({ v: 1, global: parts, members })), members, global: parts, justVersion, programs };
}

const sanitizedEnv = env => Object.fromEntries(Object.entries(env).filter(([key]) => !key.startsWith('JUST_')));

// Every subprocess this module starts has a deadline it cannot ignore (SIGKILL at the timeout), and
// the shadow step as a whole has one budget per process: once spent, it says so once and stops.
const DEFAULT_BUDGET = Object.freeze({ totalMs: 5000, callMs: 2000 });
let budget = { ...DEFAULT_BUDGET, spentMs: 0, exhausted: false, announced: false };
let versions = new Map();
let models = new Map();
let reads = new Map();
let closures = new Map();
let noBaseAnnounced = false;

/**
 * Run `fn` (synchronous) with caches and a budget of its own, and put the live ones back afterwards,
 * also when it throws. A shadow whose spawns can be cut, or whose diff is filtered, runs in here: what
 * it reads is then never an answer a live decision of a later gate finds, and what it spends is not
 * taken from the recipe-key shadow's budget. The price is a cold start. `fn` is given a question to
 * ask at any time: did a `just --version` in here fail? Two digests that both lack it would compare equal.
 */
export function withPrivateRecipeState(fn, { totalMs = DEFAULT_BUDGET.totalMs, callMs = DEFAULT_BUDGET.callMs } = {}) {
  const live = { budget, versions, models, reads, closures, noBaseAnnounced };
  budget = { totalMs, callMs, spentMs: 0, exhausted: false, announced: false };
  versions = new Map();
  models = new Map();
  reads = new Map();
  closures = new Map();
  noBaseAnnounced = false;
  try {
    return fn(() => [...versions.values()].includes(null));
  } finally {
    ({ budget, versions, models, reads, closures, noBaseAnnounced } = live);
  }
}

/** A spawn with an enforced deadline: `timeoutMs`, killed with SIGKILL, never longer. */
function bounded(spawn, timeoutMs) {
  return (bin, args, opts = {}) => spawn(bin, args, { ...opts, timeout: Math.max(1, Math.floor(timeoutMs())), killSignal: 'SIGKILL' });
}

/** The shadow's spawn: each call is bounded by what is left of the process budget, and its time is counted. */
function budgeted(spawn) {
  return (bin, args, opts = {}) => {
    const left = budget.totalMs - budget.spentMs;
    if (left <= 0) {
      budget.exhausted = true;
      return { status: null, stdout: '', stderr: '', error: { code: 'EBUDGET' } };
    }
    const started = Date.now();
    try {
      return bounded(spawn, () => Math.min(budget.callMs, left))(bin, args, opts);
    } finally {
      budget.spentMs += Date.now() - started;
      if (budget.spentMs >= budget.totalMs) budget.exhausted = true;
    }
  };
}

// A cache key for one run of `bin` in `env`: the path, the file it names on disk (another file at the
// same path is another just) and the sanitized environment. The version and the dump use the same
// key, so a dump is never paired with the version another binary or environment reported.
function binIdentity(bin) {
  try {
    const stat = statSync(bin);
    return `${stat.dev}:${stat.ino}:${stat.size}:${stat.mtimeMs}`;
  } catch {
    return '';
  }
}
const runKey = (bin, env) => `${bin}\0${binIdentity(bin)}\0${sha(json(sanitizedEnv(env)))}`;

function justVersionOf(bin, env, run) {
  const key = runKey(bin, env);
  if (!versions.has(key)) {
    const r = run(bin, ['--version'], { encoding: 'utf8', env: sanitizedEnv(env) });
    versions.set(key, r?.status === 0 ? String(r.stdout).trim() : null);
  }
  return versions.get(key);
}

/** The parsed dump of `text`, once per just binary, text and environment per process: `{ dump, version }` or `{ why }`.
 * The environment is in the key because just expands x"…" strings and env() defaults when it parses. */
function modelOf(text, { env, run, justBin }) {
  const bin = justBin || resolveBin('just', [], env);
  if (!bin) return { why: 'just not on PATH' };
  const key = `${runKey(bin, env)}\0${sha(text)}`;
  if (models.has(key)) return models.get(key);
  let model;
  let dir = null;
  try {
    dir = mkdtempSync(join(resolve(tmpdir()), 'gate-recipe-dump-'));
    const path = join(dir, 'justfile');
    writeFileSync(path, text);
    const r = run(bin, ['--justfile', path, '--working-directory', dir, '--dump', '--dump-format', 'json'], {
      cwd: dir, encoding: 'utf8', env: sanitizedEnv(env), maxBuffer: 64 * 1024 * 1024,
    });
    if (r?.error) model = { why: r.error.code === 'ETIMEDOUT' ? 'just --dump timed out and was killed' : `just did not run (${r.error.code || r.error.message})` };
    else if (r?.status !== 0) model = { why: `dump failed: ${String(r?.stderr || '').trim().split('\n')[0] || `exit ${r?.status}${r?.signal ? ` ${r.signal}` : ''}`}` };
    else {
      try { model = { dump: JSON.parse(r.stdout), version: justVersionOf(bin, env, run) }; }
      catch { model = { why: 'dump is not JSON' }; }
    }
  } catch (error) {
    model = { why: String(error?.message || error).split('\n')[0] };
  } finally {
    if (dir) rmSync(dir, { recursive: true, force: true });
  }
  // A budget refusal is not a fact about these bytes, so it is not remembered.
  if (model.why !== 'just did not run (EBUDGET)') models.set(key, model);
  return model;
}

/** The closure digest of `recipe` in justfile `text`. Never throws; its subprocesses are bounded. */
export function recipeClosureFromText(text, recipe, { env = process.env, spawn = spawnSync, mentions = false, justBin = null, run = null, file = 'justfile' } = {}) {
  try {
    if (IMPORT_OR_MOD.test(text)) return { why: 'the justfile has an import or module' };
    const model = modelOf(text, { env, justBin, run: run || bounded(spawn, () => DEFAULT_BUDGET.callMs) });
    if (model.why) return { why: model.why };
    return closureOfDump(model.dump, text, recipe, { justVersion: model.version, mentions, file });
  } catch (error) {
    return { why: String(error?.message || error).split('\n')[0] };
  }
}

function gitRead(root, args, run) {
  try {
    const r = run('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
    return r?.status === 0 ? r.stdout : null;
  } catch {
    return null;
  }
}

/** One git read per repository and arguments per process. */
function memoRead(root, args, run) {
  const key = `${resolve(root)}\0${args.join('\0')}`;
  if (reads.has(key)) return reads.get(key);
  // A caller's runner may have its own budget (recipe-scoped selection does): a refusal from it is
  // not a fact about the repository, so it is never remembered for the next reader.
  let refused = false;
  const value = gitRead(root, args, (bin, argv, opts) => {
    const r = run(bin, argv, opts);
    if (r?.error?.code === 'EBUDGET') refused = true;
    return r;
  });
  if (!budget.exhausted && !refused) reads.set(key, value);
  return value;
}

const blobAt = (root, commit, run, file = 'justfile') => memoRead(root, ['rev-parse', '--verify', '--quiet', `${commit}:${file}`], run)?.trim() || null;

/** The closure digest of `recipe` in the root justfile at `commit`, from the commit's bytes. */
export function recipeClosureAt(root, commit, recipe, { env = process.env, spawn = spawnSync, justBin = null, run = null, file = 'justfile', fresh = false } = {}) {
  const runner = run || bounded(spawn, () => DEFAULT_BUDGET.callMs);
  const read = fresh ? gitRead : memoRead;
  const blob = read(root, ['rev-parse', '--verify', '--quiet', `${commit}:${file}`], runner)?.trim();
  if (!blob) return { why: `no justfile at ${String(commit).slice(0, 9)}` };
  const key = `${resolve(root)}\0${blob}\0${recipe}\0${file}`;
  if (!fresh && closures.has(key)) return closures.get(key);
  const text = read(root, ['cat-file', 'blob', blob], runner);
  if (text === null) return { why: `justfile ${blob.slice(0, 9)} unreadable` };
  const result = recipeClosureFromText(text, recipe, { env, justBin, run: runner, file });
  if (!fresh && !budget.exhausted && result.why !== 'just did not run (EBUDGET)') closures.set(key, result);
  return result;
}

function addLiteralShellPrograms(text, dir, paths) {
  if (text.includes('<<') || /\b(?:cd|pushd|popd)\b/.test(text)) return;
  for (const line of text.split(/\r?\n/)) {
    if (!/^\s*(?:exec\s+)?(?:node|python3?|bash|sh|source|\.)\s+/.test(line)) continue;
    const [words] = simpleCommands(line);
    const argv = words[0].value === 'exec' ? words.slice(1) : words;
    const operand = argv[1]?.value === '--test' && argv[0].value === 'node' ? argv[2] : argv[1];
    if (!operand || operand.dynamic || !/^(?!-)[\w.][\w./-]*\.(?:[cm]?[jt]s|py|sh|bash)$/.test(operand.value) ||
        traversesParentAfterDirectory(operand.value)) continue;
    const path = posix.join(dir, operand.value);
    if (!leavesTree(path)) paths.add(path);
  }
}

function addLiteralChildPrograms(text, dir, paths) {
  // A direct, literal call with an argv array in the inherited cwd. A computed
  // program or a cwd supplied in options has no inferred child path.
  if (!/import\s*\{[^}]*\b(?:execFileSync|spawnSync)\b[^}]*\}\s*from\s*['"](?:node:)?child_process['"]/.test(text) ||
      /\bchdir\b/.test(text)) return;
  const child = /^\s*(?:(?:const|let)\s+\w+\s*=\s*)?(?:execFileSync|spawnSync)\(\s*(?:process\.execPath|['"](?:node|bash|sh|python3?)['"])\s*,\s*\[\s*(['"])([\w./-]+\.(?:[cm]?[jt]s|py|sh|bash))\1\s*(?:,\s*['"][\w./-]*['"]\s*)*\]\s*\)\s*;?\s*$/gm;
  for (const match of text.matchAll(child)) {
    const path = posix.join(dir, match[2]);
    if (!posix.isAbsolute(match[2]) && !traversesParentAfterDirectory(match[2]) && !leavesTree(path)) paths.add(path);
  }
}

function reachLookupError(root, commit, read, run, sources, recipe, project, listings = []) {
  if (sha(sources.get(REACH_PROGRAM) || '') !== REACH_SHA256) return 'unreviewed program lookups: ' + REACH_PROGRAM;
  const config = JSON.parse(sources.get('genesis/build-manifest.json') || 'null')?.gate?.projects?.['reach-drift'];
  const declared = config?.inputs?.sources;
  if (config?.run?.recipe !== recipe || config.run.kind !== 'root-just' || config.dir !== '.' ||
      (project && ((project.name && project.name !== 'reach-drift') || project.dir !== config.dir || json(project.inputs) !== json(config.inputs))) ||
      !Array.isArray(config.inputs?.buildProcess) || !config.inputs.buildProcess.includes(REACH_PROGRAM) ||
      !Array.isArray(declared) || !declared.includes(REACH_SCHEMA) ||
      !REACH_DIRS.every(dir => declared.includes(dir + '/*.json') || declared.includes(dir + '/**'))) {
    return 'reach-drift data lookup is outside the declared manifest inputs';
  }
  // Only direct JSON children can be opened by the audited walks. These data
  // bytes stay in the candidate's normal key. Indirection cannot certify a read.
  const ids = [];
  for (const dir of REACH_DIRS) {
    const children = read(root, ['ls-tree', '-z', commit + ':' + dir], run);
    if (children === null) return 'unreadable data directory ' + dir;
    const names = [];
    for (const row of children.split('\0').filter(Boolean)) {
      const tab = row.indexOf('\t');
      if (!row.slice(tab + 1).endsWith('.json')) continue;
      const blob = /^(?:100644|100755) blob ([0-9a-f]+)$/.exec(row.slice(0, tab));
      if (!blob) return 'non-regular data lookup ' + dir + '/' + row.slice(tab + 1);
      ids.push(blob[1]);
      names.push(row.slice(tab + 1));
    }
    listings.push({ path: dir, suffix: '.json', names: names.sort(), lookup: 'reach-drift data directory' });
  }
  if (ids.length) {
    const r = run('git', ['cat-file', '--batch-check=%(objectname) %(objecttype)'], {
      cwd: root, input: ids.join('\n') + '\n', encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
    });
    if (r?.status !== 0 || r.stdout !== ids.map(id => id + ' blob\n').join('')) return 'unreadable reach-drift data blob';
  }
  return null;
}


function schemaDnaLookups({ root, commit, read, run, sources, recipe, project, readData }) {
  if (sha(sources.get(DNA_PROGRAM) || '') !== DNA_SHA256) throw new Error('unreviewed program lookups: ' + DNA_PROGRAM);
  const manifest = JSON.parse(sources.get(DNA_MANIFEST));
  const config = manifest.gate?.projects?.['schema-dna'];
  const step = manifest.steps?.['schema-dna'];
  if (config?.run?.recipe !== recipe || config.run.kind !== 'root-just' || config.dir !== '.' ||
      json(config.steps) !== json(['schema-dna']) || !Array.isArray(step?.inputs?.sources) ||
      !['elohim/sdk/schemas/**', 'elohim/holochain/dna/**'].every(source => step.inputs.sources.includes(source)) ||
      (project && ((project.name && project.name !== 'schema-dna') || project.dir !== '.' ||
        json(project.steps) !== json(config.steps)))) throw new Error('schema-dna dispatched outside its whole-project input scope');

  const scripts = JSON.parse(sources.get('package.json')).scripts;
  if (scripts?.['schema:check-dna'] !== 'node ' + DNA_PROGRAM ||
      Object.hasOwn(scripts, 'preschema:check-dna') || Object.hasOwn(scripts, 'postschema:check-dna')) {
    throw new Error('schema-dna direct recipe differs from its package command or hooks');
  }
  const listing = read(root, ['ls-tree', '-z', commit + ':' + DNA_ENUMS], run);
  if (listing === null) throw new Error('unreadable schema-dna enum directory');
  const enums = [];
  const names = [];
  for (const row of listing.split('\0').filter(Boolean)) {
    const name = row.slice(row.indexOf('\t') + 1);
    if (!name.endsWith('.schema.json')) continue;
    if (!/^(?:100644|100755) blob /.test(row) || !/^[\w.-]+$/.test(name)) throw new Error('unsupported schema-dna enum entry: ' + name);
    enums.push(DNA_ENUMS + '/' + name);
    names.push(name);
  }
  const manifests = DNA_DOMAINS.map(domain => 'elohim/sdk/domains/' + domain + '/manifest.json');
  const selectors = [...enums, ...manifests, DNA_RUST + 'generated_enums.rs', DNA_RUST + 'generated_attestation_kinds.rs'];
  readData(selectors);
  // Each target names every selector field that resolved it, for the execution-root disk checks.
  const targets = new Map();
  const resolved = (target, by) => targets.set(target, [...(targets.get(target) || []), by]);
  for (const file of enums) {
    const mirror = JSON.parse(sources.get(file))._dnaMirror;
    if (!mirror) continue;
    if (mirror.file !== DNA_RUST + 'lib.rs') throw new Error('unsupported schema-dna _dnaMirror locator in ' + file);
    resolved(mirror.file, file + '#_dnaMirror.file');
  }
  for (const file of manifests) {
    const domain = JSON.parse(sources.get(file));
    for (const field of ['attestations', 'governance-actions']) {
      const ref = domain[field]?.$ref;
      if (!ref) continue;
      if (ref !== './manifest/' + field + '.json') throw new Error('unsupported schema-dna $ref for ' + file + '#' + field);
      resolved(posix.join(dirname(file), ref), file + '#' + field + '.$ref');
    }
  }
  if (targets.size) readData([...targets.keys()]);
  return {
    targets: [...targets.keys()].sort(),
    resolvedBy: targets,
    selectors,
    listing: { path: DNA_ENUMS, suffix: '.schema.json', names: names.sort(), lookup: 'schema-dna enum directory' },
  };
}

// H3 guards on a contract script's own text (its bytes are pinned, so these only catch a contract
// edited out of step with its script; the command-word lint is a guard, not a proof).
export function contractTextRows(path, contract, text) {
  const rows = [];
  const dir = posix.dirname(path);
  const named = new Set();
  for (const [, anchor, target] of text.matchAll(/\$\{?(repo|here)\}?\/([\w./-]+\.(?:sh|bash|mjs|cjs|js|py))\b/g)) {
    const child = anchor === 'here' ? posix.join(dir, target) : posix.normalize(target);
    named.add(child);
    if (!contract.executes.includes(child)) rows.push(`recipe contract omits a program ${path} runs: ${child}`);
  }
  for (const child of contract.executes) {
    if (!named.has(child)) rows.push(`recipe contract names a program ${path} does not run: ${child}`);
  }
  for (const [, cwd] of text.matchAll(/(?:^|[\s(;&|])cd[ \t]+([\w./-]+)/gm)) {
    if (!contract.cwds.includes(cwd)) rows.push(`recipe contract omits a working directory of ${path}: ${cwd}`);
  }
  for (const cwd of contract.cargoCwds) {
    if (!contract.cwds.includes(cwd)) rows.push(`recipe contract cargo working directory is not one of its own: ${cwd}`);
  }
  if (/\bcargo\b[^\n]*(?:--config\b|[ \t]-Z|[ \t]\+[\w.-]+)/.test(text)) rows.push(`recipe contract script selects cargo configuration by operand: ${path}`);
  if (Array.isArray(contract.imports)) {
    for (const [, from, plain] of text.matchAll(/^(?:from[ \t]+([\w.]+)[ \t]+import\b|import[ \t]+([\w.]+))/gm)) {
      const module = from || plain;
      if (!contract.imports.includes(module)) rows.push(`recipe contract omits an import of ${path}: ${module}`);
    }
  }
  return rows;
}

function contractBindingRow(contract, { sources, recipe, file, project }) {
  const binding = contract.binding;
  const config = JSON.parse(sources.get(binding.manifest) || 'null')?.gate?.projects?.[binding.project];
  // The live registry prefixes relative paths with ./ and the commit reader does not.
  const manifest = project?.manifestPath;
  if (contract.cwd && (config?.run?.cargo?.profile !== 'dev' ||
      (project && (project.run?.cargo?.profile !== 'dev' || project.run?.recipe !== recipe ||
        (manifest && manifest !== binding.manifest && manifest !== './' + binding.manifest))))) {
    return 'step recipe dispatched outside its native profile: ' + recipe;
  }
  if (file !== binding.file || recipe !== binding.recipe || config?.run?.recipe !== recipe ||
      config.run.kind !== binding.kind || config.dir !== binding.dir ||
      (config.run.cargo?.workspace ?? null) !== (binding.workspace ?? null) ||
      (project && ((project.name && project.name !== binding.project) || project.dir !== config.dir ||
        project.run?.kind !== binding.kind || (project.run?.cargo?.workspace ?? null) !== (binding.workspace ?? null)))) {
    return `recipe contract dispatched outside its binding: ${binding.recipe}`;
  }
  return null;
}

/** Repository programs named by a manifest-selected recipe at a commit. A partial
 * inventory can prove a named file changed. Only a complete one has a digest.
 * Unknown executables (including internals of scripts we can name) stay visible.
 * `inventorySpawn` starts the whole-tree reads of the tree and TypeScript gates. Only a reading that must
 * watch every program sets it; a live caller leaves it out and those reads run directly, with no deadline.
 */
export function recipeProgramInventoryAt(root, commit, recipe, options = {}) {
  const { file = 'justfile', spawn = spawnSync } = options;
  const execute = options.run || bounded(spawn, () => DEFAULT_BUDGET.callMs);
  const immutableEnv = { ...gitEnv(), GIT_NO_REPLACE_OBJECTS: '1', GIT_NO_LAZY_FETCH: '1',
    GIT_GRAFT_FILE: '/dev/null', GIT_ALLOW_PROTOCOL: '' };
  const run = (bin, args, opts) => execute(bin, args, bin === 'git' ? { ...opts, env: immutableEnv } : opts);
  const oid = gitRead(root, ['rev-parse', '--verify', '--end-of-options', String(commit) + '^{commit}'], run)?.trim();
  if (!oid || !/^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(oid)) {
    return { paths: [], inputs: [], unresolved: ['recipe commit unavailable'], unavailable: 'recipe commit unavailable', digest: null,
      lookupInventory: { selectors: [], listings: [], targets: [], recipeFiles: [] } };
  }
  commit = oid;
  const closure = recipeClosureAt(root, commit, recipe, { ...options, run, fresh: true });
  if (closure.why) return { paths: [], inputs: [], unresolved: [closure.why], unavailable: closure.why, digest: null,
    lookupInventory: { selectors: [], listings: [], targets: [], recipeFiles: [] } };
  const paths = new Set(closure.programs.paths.map(path => posix.join(dirname(file), path)));
  const unresolved = new Set(closure.programs.unresolved);
  if (closure.programs.usesRootSubstitution && !/^[\w./-]+$/.test(resolve(root))) unresolved.add('justfile directory needs shell quoting');
  const inputs = new Map();
  const sources = new Map();
  // Candidate data read by an audited lookup: never machinery inputs, but the
  // execution-root disk checks need each entry the lookup read or resolved.
  const dataEntries = new Map();
  // recipeFiles: the recipe file the gate's `just` reads live from its checkout. It stays out of the
  // machinery rows and the digest (its unrelated recipes are not this gate's machinery), but the
  // execution-root disk checks hold each checkout's file to that checkout's own commit.
  const lookupInventory = { selectors: [], listings: [], targets: [], recipeFiles: [] };
  let lookups = [];
  let unavailable = null;
  const reviewed = new Map();
  let suiteView;
  const pythonViews = new Map();
  const contractCwds = new Set();
  const refusedEnv = new Set();
  const missing = why => { unavailable ||= why; unresolved.add(why); };
  const read = gitRead;
  const pins = new Map();
  const pinAt = path => {
    const parts = path.split('/');
    for (let i = 1; i < parts.length; i++) {
      const prefix = parts.slice(0, i).join('/');
      if (!pins.has(prefix)) {
        const listing = read(root, ['ls-tree', '-z', '--full-tree', commit, '--', prefix], run);
        const oid = /^160000 commit ([0-9a-f]+)\t/.exec(listing || '')?.[1];
        pins.set(prefix, oid ? { oid, store: moduleStore(root, prefix, oid, gitEnv(), run) } : null);
      }
      if (pins.get(prefix)) return prefix;
    }
    return null;
  };
  function readPrograms(names, cwd = root, rev = commit, prefix = '', data = false) {
    const local = names.map(path => path.slice(prefix.length));
    const listing = read(cwd, ['ls-tree', '-z', '--full-tree', rev, '--', ...local], run);
    if (listing === null) throw new Error('program tree unavailable');
    const regular = new Map();
    for (const row of listing.split('\0')) {
      const match = /^(100(?:644|755)) blob ([0-9a-f]+)\t([\s\S]+)$/.exec(row);
      if (match) regular.set(prefix + match[3], [prefix + match[3], match[1], match[2]]);
    }
    const blobs = catBlobs(run, cwd, [...regular.values()].map(([, , oid]) => oid));
    for (const path of names) {
      const entry = regular.get(path);
      const text = entry && blobs.get(entry[2]);
      if (text == null) {
        const pin = !data && cwd === root && !entry && pinAt(path);
        if (pin && pins.get(pin).store) {
          const { oid, store } = pins.get(pin);
          readPrograms([path], store, oid, pin + '/');
        } else missing('unreadable or non-regular program ' + path);
      } else {
        if (!data) inputs.set(path, entry);
        else dataEntries.set(path, entry);
        sources.set(path, text);
      }
    }
  }
  try {
    // Unrelated recipes stay outside the semantic digest, but the recipe file
    // itself must be a readable regular file even when it names no programs.
    readPrograms([file]);
    const recipeEntry = inputs.get(file);
    if (recipeEntry) lookupInventory.recipeFiles.push({ path: file, mode: recipeEntry[1], oid: recipeEntry[2], lookup: 'gate recipe file' });
    inputs.delete(file);
    if (closure.global.just === sha('null')) missing('just version unavailable');
    if (closure.programs.nestedJust) {
      // The manifest-selected launch names a justfile explicitly, but "just child"
      // searches in the current directory. Only the ordinary 1.58 name lookup
      // observed on an admitted version is closed. A unique committed local file prevents ascent.
      const dir = posix.dirname(file);
      const revision = dir === '.' ? commit : commit + ':' + dir;
      const listing = read(root, ['ls-tree', '-z', revision], run);
      const found = (listing || '').split('\0').map(row => row.slice(row.indexOf('\t') + 1))
        .filter(name => /^\.?justfile$/iu.test(name)).map(name => posix.join(dir, name));
      // Only an admitted version's name lookup was observed; another just on PATH is named with its cure,
      // because nothing else says why every nested-Just gate stops reusing (Ethosengine, 2026-12-05:
      // /usr/local/bin/just 1.59.0 ahead of the pinned 1.58.0 reddened five recipe-key tests on dev).
      if (!justAdmitted(closure.global.just) && closure.global.just !== sha('null')) {
        unresolved.add(justPinMismatch(closure.justVersion));
      }
      // A relative or empty PATH entry resolves `just` against each recipe's own directory, so the
      // nested call can run another binary than the admitted one the checkout root resolved.
      const lookupEnv = options.env || process.env;
      const relative = [...new Set(String(lookupEnv.PATH ?? '').split(':').filter(entry => !entry.startsWith('/')))];
      if (relative.length) {
        unresolved.add(`nested Just lookup unverified: PATH entry ${relative.map(entry => JSON.stringify(entry)).join(', ')} `
          + 'is relative or empty, so `just` inside a recipe resolves against that recipe\'s own directory '
          + '(cure: give the gate an environment whose PATH entries are all absolute; an empty entry is often a trailing or doubled colon)');
      }
      if (closure.programs.unexportsPath) {
        unresolved.add('nested Just lookup unverified: the justfile unexports PATH, so `just` inside a recipe resolves on '
          + 'the shell\'s default path, not the admitted one (cure: remove `unexport PATH`)');
      }
      if (found.length !== 1 || found[0] !== file || !justAdmitted(closure.global.just) ||
          Object.entries(lookupEnv).some(([key, value]) => key.startsWith('JUST_') && value)) {
        unresolved.add('nested Just lookup is ambiguous or unverified');
        for (const candidate of found) if (candidate !== file) paths.add(candidate);
      }
    }
    if (closure.programs.bindings.includes('genesis/orchestrator/baseline-recovery-test.groovy')) {
      // The bootstrap holds the pnpm layout, manifests and lock. A locked package
      // is not proof of the JVM's wildcard expansion on this device.
      unresolved.add('test-baseline-recovery: JVM and installed npm-groovy-lint classpath require verification');
      for (const key of ['JDK_JAVA_OPTIONS', 'JAVA_TOOL_OPTIONS', '_JAVA_OPTIONS', 'GROOVY_OPTS']) {
        if ((options.env || process.env)[key]) unresolved.add('test-baseline-recovery: JVM startup override ' + key);
      }
    }
    const packages = new Map();
    for (const [manifest, name] of closure.programs.packages) {
      paths.add(manifest);
      if (!packages.has(manifest)) packages.set(manifest, new Set());
      packages.get(manifest).add(name);
    }
    if (closure.programs.bindings.includes(BERTH_TEST)) {
      // runpy, SourceFileLoader, the copied guest CLI and explicit --justfile.
      for (const path of [BERTH_TEST, 'genesis/agentic/bin/berth', '.claude/hooks/berth-session.py', 'justfile',
        // berth loads these via runpy for room and carry checks.
        '.claude/hooks/cargo-disk-guard.py', 'genesis/agentic/bin/held-tool-watch',
        ...['__init__', 'session', 'deadline', 'epr_client'].map(name => PY_LIB + '/' + name + '.py')]) paths.add(path);
      unresolved.add('test-berth: nested Just dispatch and Python imports remain unaudited');
    }
    if (closure.programs.bindings.includes(HARVEST_SCRIPT)) {
      const dir = PY_LIB + '/__tests__';
      const listing = read(root, ['ls-tree', '-z', commit + ':' + dir], run);
      const suites = (listing || '').split('\0').map(row => row.slice(row.indexOf('\t') + 1))
        .filter(name => /^ci_harvest_[\s\S]*_test\.py$/.test(name));
      if (!suites.length) missing('test-harvest: no readable committed suites');
      for (const name of suites) paths.add(dir + '/' + name);
      paths.add(HARVEST_SCRIPT);
      // ci-harvest launches both Node entry points directly. Follow their
      // relative imports in the same commit as the Python suites.
      paths.add('genesis/orchestrator/delivery-series.mjs');
      paths.add('genesis/orchestrator/scripts/brit-attest.mjs');
      // ci-harvest loads the parser by filename when harvesting quiesce evidence.
      paths.add('genesis/scripts/quiesce-timeline.py');
      paths.add(PY_LIB + '/__init__.py');
      paths.add(PY_LIB + '/concern_routes.py');
      unresolved.add('test-harvest: working-tree glob and Python imports remain unaudited');
    }
    const reach = closure.programs.bindings.includes(REACH_PROGRAM);
    const dna = closure.programs.bindings.includes(DNA_PROGRAM);
    // H3: each bound contract script, and recursively every program it runs, each either another
    // contract or an audited bootstrap program; nothing else it reaches counts as reviewed.
    const walk = path => {
      if (reviewed.has(path)) return;
      paths.add(path);
      if (Object.hasOwn(CONTRACTS, path)) {
        reviewed.set(path, 'contract');
        const contract = CONTRACTS[path];
        for (const cwd of contract.cargoCwds) contractCwds.add(cwd);
        for (const name of contract.envRefused) refusedEnv.add(name);
        for (const child of contract.executes) walk(child);
        for (const [fixture, pin] of Object.entries(contract.fixtureInputs || {})) {
          paths.add(fixture);
          reviewed.set(fixture, pin);
        }
      } else if (Object.hasOwn(PROGRAMS, path)) {
        reviewed.set(path, 'program');
      } else {
        unresolved.add('recipe contract runs an unreviewed program: ' + path);
      }
    };
    const contracts = [];
    const python = closure.programs.bindings.filter(value => value.startsWith(pyLauncher + '#'));
    if (python.length) {
      walk(pyLauncher);
      const entries = treeEntries(root, commit, immutableEnv, run);
      for (const entry of python) {
        const side = entry.split('#')[1];
        for (const row of pythonEntries(side, entries)) pythonViews.set(row.path, row);
      }
      if (recipe !== 'gate-tree') unresolved.add('Python fixture outside gate-tree');
    }
    if (closure.programs.bindings.includes(tsLauncher)) {
      const binding = tsGates.find(row => row.file === file && row.recipe === recipe);
      if (!binding) throw new Error('unexpected TypeScript gate dispatch');
      walk(tsLauncher);
      contracts.push({ binding });
      paths.add(binding.manifest);
      reviewed.set(binding.manifest, 'binding');
      for (const name of ['NODE_OPTIONS', 'NODE_PATH', 'BASH_ENV', 'ENV']) refusedEnv.add(name);
      try {
        const view = tsInventory(root, commit, binding, immutableEnv, options.inventorySpawn);
        suiteView = { ...view, digest: view.judge };
      }
      catch (error) { unresolved.add(binding.project + ': ' + error.message.split('\n')[0]); }
    }
    const steps = closure.programs.steps;
    if (steps) {
      if (recipeEntry?.[1] !== '100644') unresolved.add('unexpected step recipe mode');
      contracts.push(steps);
      paths.add(steps.binding.manifest);
      reviewed.set(steps.binding.manifest, 'binding');
      contractCwds.add(steps.cwd);
      if (steps.bodySha256) refusedEnv.add('CDPATH');
      for (const child of [...STEP_PROGRAMS, ...(steps.programs || [])]) walk(child);
      for (const [fixture, pin] of Object.entries(steps.fixtureInputs || {})) {
        paths.add(fixture);
        reviewed.set(fixture, pin);
      }
    }
    for (const path of closure.programs.bindings) {
      if (path !== NAMED_SUITE.path && !Object.hasOwn(CONTRACTS, path)) continue;
      const contract = path === NAMED_SUITE.path ? NAMED_SUITE : CONTRACTS[path];
      if (contract !== NAMED_SUITE) walk(path);
      contracts.push(contract);
      paths.add(contract.binding.manifest);
      reviewed.set(contract.binding.manifest, 'binding');
    }
    const launchEnv = options.env || process.env;
    for (const name of [...refusedEnv].sort()) {
      if (launchEnv[name]) unresolved.add('recipe contract lookup override: ' + name);
    }
    if (dna) {
      paths.add('package.json');
      paths.add(DNA_MANIFEST);
    }
    if (reach) {
      paths.add('genesis/build-manifest.json');
      paths.add(REACH_SCHEMA);
    }
    // Suite steps inherit the runner's cwd even for files outside its directory.
    const suiteEntries = new Set();
    const named = closure.programs.bindings.includes(NAMED_SUITE.path);
    const directTree = closure.programs.bindings.includes(DIRECT_TREE);
    const tree = directTree || closure.programs.bindings.includes(TREE_PACKAGE);
    if (directTree) {
      const binding = { ...NAMED_SUITE.binding, recipe: 'gate-tree', project: 'orchestrator-tree',
        workspace: 'elohim/eprfs' };
      contracts.push({ binding, cwd: binding.dir });
      paths.add(binding.manifest);
      reviewed.set(binding.manifest, 'binding');
      contractCwds.add(binding.dir);
      contractCwds.add(binding.workspace);
      for (const name of ['BASH_ENV', 'ENV', 'NODE_OPTIONS', 'NODE_PATH', 'JUST_NO_DEPS']) {
        if (launchEnv[name]) unresolved.add('tree lookup override: ' + name);
      }
    }
    // Only the exact runner and reviewed list select the groups, probes, modules,
    // environment and reporter arguments below. Never import a candidate runner.
    let dispatch = false;
    if (named || tree) {
      const runner = NAMED_SUITE.path, list = NAMED_SUITE.list;
      readPrograms([runner, list]);
      dispatch = sha(sources.get(runner) ?? '') === 'aabd22670bf5802019746ef19f220e3fecb7f8c59e49a809a4b384c427121f36' &&
        sha(sources.get(list) ?? '') === 'e2e0b4a315163caf474547de55e31d80fe573f247827e5c25589ab7633c2ceef';
      if (!dispatch) unresolved.add(named ? 'gate: named suite dispatch remains unaudited' : 'test-suite-tree: unreviewed dispatch');
      else {
        const listText = sources.get(list);
        const side = named ? 'named' : 'tree';
        readPrograms(['pnpm-lock.yaml']);
        try {
          const lock = sources.get('pnpm-lock.yaml');
          const digest = named ? verifyViewPackages(root, JSON.parse(listText).modules, lock).packages
            : treeLoaderDigest(root, lock);
          checkCarriedPackages(side, digest);
          if (named) {
            // Dynamic shell fixtures run in a materialised view. Bind *all* its
            // files, including submodule inputs, to E even if no literal import
            // names them. A change outside the projection can still be carried.
            const view = suiteInventory({ root, commit, listText, env: immutableEnv, spawn: run });
            const projected = [...view.entries, ...view.pins.flatMap(pin => pin.entries)];
            if (projected.some(row => !['100644', '100755'].includes(row.mode))) {
              throw new Error('non-regular named suite input');
            }
            suiteView = view;
          } else if (directTree) {
            // This suite evaluates arbitrary fixtures and Git history. Restrict
            // carrying to the complete reviewed recipe and identical source revision.
            if (sha(sources.get(file) ?? '') !== 'e93ccaad91d47eee83407ed4fb566fc1d9c5bcd0777345f70f20ef8c7c847cf2') {
              throw new Error('unreviewed tree gate recipe');
            }
            suiteView = treeViewInventory(root, commit, options.inventorySpawn);
          }
        } catch (error) { unresolved.add(side + ' suite: ' + error.message.split('\n')[0]); }
      }
    }
    const directEntry = path => suiteEntries.has(path) || closure.programs.paths.includes(posix.relative(dirname(file), path));
    const projected = new Set(suiteView?.entries.map(row => row.path));
    const visited = new Set();
    while (true) {
      const next = [...paths].filter(path => !visited.has(path));
      if (!next.length) break;
      readPrograms(next);
      for (const path of next) {
        visited.add(path);
        const text = sources.get(path);
        if (text == null) continue;
        if (dispatch && Object.hasOwn(PROGRAMS, path) && !reviewed.has(path)) reviewed.set(path, 'program');
        if (!projected.has(path) && !packages.has(path) && !reviewed.has(path) && !(dna && [DNA_PROGRAM, DNA_MANIFEST, 'package.json'].includes(path)) &&
            !(reach && [REACH_PROGRAM, REACH_SCHEMA, 'genesis/build-manifest.json'].includes(path))) {
          unresolved.add('unreviewed program lookups: ' + path);
        }
        if (path === JENKINS_LINT) paths.add(CPS_HOOK);
        // GroovyShell parses production methods extracted from this file.
        // Track the whole source even if the method list changes.
        if (path === 'genesis/orchestrator/baseline-recovery-test.groovy') {
          paths.add('genesis/orchestrator/Jenkinsfile');
        }
        if (path === NAMED_SUITE.list && closure.programs.bindings.includes(NAMED_SUITE.path)) {
          suitePrograms(text, paths, suiteEntries, unresolved, 'named', dispatch);
        } else if (path === NAMED_SUITE.list && tree) {
          suitePrograms(text, paths, suiteEntries, unresolved, 'tree', dispatch, Boolean(suiteView));
        } else if (packages.has(path)) {
          const scripts = JSON.parse(text).scripts || {};
          if (path === TREE_PACKAGE && closure.programs.bindings.includes(TREE_PACKAGE)) {
            if (scripts['test:tree'] === 'node suite-run.mjs tree') paths.add(NAMED_SUITE.list);
            else unresolved.add('test-suite-tree: unrecognized package dispatch');
          }
          for (const name of packages.get(path)) {
            if (typeof scripts[name] !== 'string') unresolved.add('package script unavailable: ' + path + '#' + name);
            for (const key of ['pre' + name, name, 'post' + name]) {
              if (typeof scripts[key] === 'string') addLiteralShellPrograms(scripts[key], dirname(path), paths);
            }
          }
        } else if (/\.[cm]?[jt]sx?$/.test(path)) {
          // Reuse the governance walk, reading each generation in one batch so
          // a missing child leaves the other import paths observable.
          const runtime = /\.[cm]?tsx?$/.test(path)
            ? text.replace(/^[ \t]*(?:import|export)\s+type\s+[^\n;]+\s+from\s*['"][^'"]+['"];?[ \t]*$/gm, '')
            : text;
          const imports = literalImportClosure([path], current => current === path ? runtime : '', (from, specifier) => {
            const target = posix.join(dirname(from), specifier);
            if (leavesTree(target) || !/^[\w./-]+$/.test(target)) {
              unresolved.add('unsupported relative import: ' + from + ' ' + specifier);
              return null;
            }
            // A staged tsx loader resolves a .js request to the single source.
            // Hold all competing filenames to the commit on BOTH disk checks.
            if (tree && /\.tsx?$/.test(from) && target.endsWith('.js')) {
              const dir = dirname(target);
              const listing = read(root, ['ls-tree', '-z', commit + ':' + dir], run);
              const entries = (listing || '').split('\0').filter(Boolean).map(row => ({
                name: row.slice(row.indexOf('\t') + 1), regular: /^100(?:644|755) blob /.test(row),
              }));
              const found = [];
              for (const suffix of ['.js', '.jsx', '.ts', '.tsx']) {
                const names = entries.map(entry => entry.name).filter(name => name.endsWith(suffix)).sort();
                if (!lookupInventory.listings.some(row => row.path === dir && row.suffix === suffix)) {
                  lookupInventory.listings.push({ path: dir, suffix, names, lookup: 'tsx import candidates' });
                }
                const match = entries.find(entry => entry.name === posix.basename(target, '.js') + suffix);
                if (match) {
                  found.push(match);
                  paths.add(posix.join(dir, match.name));
                }
              }
              if (!dispatch || found.length !== 1 || !found[0].regular || !/\.ts$/.test(found[0].name)) {
                unresolved.add('tsx import resolution: ' + from + ' ' + specifier);
              }
              return null;
            }
            if (posix.extname(target)) return target;
            unresolved.add('extensionless import resolution: ' + from + ' ' + specifier);
            // Node, TS and bundlers have different resolution rules. Only report
            // tracked alternatives and keep the choice unresolved.
            const candidates = [target, ...['.ts', '.tsx', '.js', '.mjs', '/index.ts', '/index.js'].map(suffix => target + suffix)];
            const list = read(root, ['ls-tree', '-z', '--full-tree', commit, '--', ...candidates], run);
            for (const row of (list || '').split('\0')) {
              if (/^(?:100644|100755) blob /.test(row)) paths.add(row.slice(row.indexOf('\t') + 1));
            }
            return null;
          });
          for (const imported of imports) {
            paths.add(imported);
            // An import of a reviewed program is reviewed only as an audited program itself.
            if (reviewed.has(path) && Object.hasOwn(PROGRAMS, imported)) reviewed.set(imported, 'program');
          }
          if (directEntry(path)) addLiteralChildPrograms(text, dirname(file), paths);
        } else if (/\.(?:ba)?sh$/.test(path) && directEntry(path)) {
          addLiteralShellPrograms(text, dirname(file), paths);
        }
      }
    }
    for (const [path, kind] of reviewed) {
      const text = sources.get(path);
      if (text == null) continue; // already a missing-program row
      if (kind === 'binding') continue;
      const pin = typeof kind === 'object' ? kind : kind === 'contract' ? CONTRACTS[path] : PROGRAMS[path];
      if (inputs.get(path)?.[1] !== pin.mode || sha(text) !== pin.sha256) {
        unresolved.add('unreviewed program lookups: ' + path);
        continue;
      }
      if (kind === 'contract') for (const row of contractTextRows(path, pin, text)) unresolved.add(row);
    }
    for (const contract of contracts) {
      const why = contractBindingRow(contract, { sources, recipe, file, project: options.project });
      if (why) unresolved.add(why);
    }
    const described = path => {
      const [, mode, oid] = dataEntries.get(path) || [];
      return { path, mode: mode || null, oid: oid || null };
    };
    if (dna) {
      const found = schemaDnaLookups({ root, commit, read, run, sources, recipe, project: options.project,
        readData: names => readPrograms(names, root, commit, '', true) });
      lookups = found.targets;
      lookupInventory.selectors.push(...found.selectors.map(path => ({ ...described(path), lookup: 'schema-dna selector' })));
      lookupInventory.listings.push(found.listing);
      lookupInventory.targets.push(...lookups.map(path => ({ ...described(path), lookup: found.resolvedBy.get(path).sort() })));
    }
    if (reach) {
      const why = reachLookupError(root, commit, read, run, sources, recipe, options.project, lookupInventory.listings);
      if (why) unresolved.add(why);
    }
  } catch (error) { missing(String(error.message).split('\n')[0]); }
  for (const [path, pin] of pins) {
    if (pin) {
      paths.add(path);
      inputs.set(path, [path, '160000', pin.oid]);
    }
  }
  // Isolated Python fixture bytes enter the digest without conferring
  // review on another launcher that reads the same path in the checkout.
  for (const { path, mode, oid } of pythonViews.values()) {
    paths.add(path);
    inputs.set(path, [path, mode, oid]);
  }
  const rows = [...inputs.values()].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0);
  for (const group of Object.values(lookupInventory)) group.sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
  return { paths: [...paths].sort(), inputs: rows, unresolved: [...unresolved].sort(), unavailable,
    digest: unresolved.size ? null : sha(json({ recipe: closure.digest, inputs: rows, ...(lookups.length && { lookups }), ...(suiteView && { suiteView: suiteView.digest }) })),
    lookupInventory, cargoCwds: [...contractCwds].sort() };
}

/** The row-141 diagnostic and the lander consume the same committed machinery inventory. */
export function gateMachineryInventoryAt(root, commit, recipe, options = {}) {
  const programs = recipeProgramInventoryAt(root, commit, recipe, options);
  const bootstrap = bootstrapInventoryAt(root, commit, { ...options, cargoCwds: programs.cargoCwds || [] });
  const paths = [...new Set([...programs.paths, ...bootstrap.paths])].sort();
  const rows = new Map();
  const unresolved = new Set([...programs.unresolved, ...bootstrap.unresolved]);
  for (const entry of [...programs.inputs, ...bootstrap.inputs]) {
    const existing = rows.get(entry[0]);
    if (existing && (entry[1] !== existing[1] || entry[2] !== existing[2])) unresolved.add('inconsistent machinery input ' + entry[0]);
    rows.set(entry[0], entry);
  }
  const inputs = paths.filter(path => rows.has(path)).map(path => rows.get(path));
  // Every directory the gate's cargo or rustup runs in: the runner's slot preflight and each cwd a
  // recipe contract names. The carrier checks their ancestry on disk (lookups.cargo).
  const cargoCwds = [...new Set([...(bootstrap.cargoCwds || []), ...(programs.cargoCwds || [])])].sort();
  return { paths, inputs, unresolved: [...unresolved].sort(), unavailable: programs.unavailable || bootstrap.unavailable,
    programs, bootstrap, cargoCwds, lookupInventory: programs.lookupInventory, digest: unresolved.size || programs.unavailable || bootstrap.unavailable || !programs.digest || !bootstrap.digest ? null : sha(json([programs.digest, bootstrap.digest])) };
}

/** Recipe names in the root justfile at `commit`, from the same bounded `just --dump` reader. */
export function recipeNamesAt(root, commit, { env = process.env, spawn = spawnSync, justBin = null, run = null } = {}) {
  const runner = run || bounded(spawn, () => DEFAULT_BUDGET.callMs);
  const blob = blobAt(root, commit, runner);
  if (!blob) return { why: `no justfile at ${String(commit).slice(0, 9)}` };
  const text = memoRead(root, ['cat-file', 'blob', blob], runner);
  if (text === null) return { why: `justfile ${blob.slice(0, 9)} unreadable` };
  const model = modelOf(text, { env, justBin, run: runner });
  if (model.why) return { why: model.why };
  return { names: Object.keys(model.dump.recipes || {}).sort() };
}

/** Reset the per-process caches and the shadow budget (tests; a gate process runs once). */
export function clearRecipeKeyCache({ totalMs = DEFAULT_BUDGET.totalMs, callMs = DEFAULT_BUDGET.callMs } = {}) {
  models.clear();
  versions.clear();
  reads.clear();
  closures.clear();
  noBaseAnnounced = false;
  budget = { totalMs, callMs, spentMs: 0, exhausted: false, announced: false };
}

/**
 * Which other piece of the closure material holds the justfile: `{ holder }`, `{ unknown }` when
 * that cannot be determined, or `{}` when none does. The manifest is read at the commit: brit
 * fingerprints the WORKING manifest, but a dirty manifest makes evidence neither reusable nor
 * recorded (dirtyPaths), and the caller makes no claim unless the tree is clean.
 */
export function recipeOtherHolder(project, material, {
  root, commit, run, includeProjectTree = true, directInputs = null, recipePath = null,
}) {
  if (includeProjectTree && project.dir === '.') return { holder: 'the root directory tree' };
  if (!material?.reads?.scope) return { unknown: 'the material names no read scope' };
  if (material.reads.scope === 'tree') return { holder: 'the whole-tree read scope' };
  const read = (material.reads.oids || []).find(row => readCovers(row.path, 'justfile'));
  if (read) return { holder: `the read set (${read.path})` };
  const holderIn = (inputs, label) => {
    if (!inputs) return null;
    if (!Array.isArray(inputs.sources || []) || !Array.isArray(inputs.buildProcess || [])) {
      return { unknown: `${label} has no readable inputs` };
    }
    const candidates = [
      ...(inputs.sources || []).map(value => ({ value, recipe: false })),
      ...(inputs.buildProcess || []).map(value => ({ value: String(value).split('@')[0], recipe: true })),
    ];
    const hit = candidates.find(({ value, recipe }) => {
      // A root-just project's exact `buildProcess: justfile` is its recipe file, not another
      // holder. A wider glob or a source declaration independently holds the bytes.
      if (recipe && recipePath && value === recipePath) return false;
      return globCovers(value, 'justfile') || picomatch(value, { dot: true })('justfile');
    });
    return hit ? { holder: `${label} (${hit.value})` } : null;
  };
  const direct = holderIn(directInputs, 'the gate inputs');
  if (direct) return direct;
  if (!project.steps?.length) return {};
  const text = memoRead(root, ['show', `${commit}:${project.manifestPath}`], run);
  if (text === null) return { unknown: `manifest ${project.manifestPath} unreadable at ${String(commit).slice(0, 9)}` };
  let manifest;
  try { manifest = JSON.parse(text); } catch { return { unknown: `manifest ${project.manifestPath} is not JSON` }; }
  for (const step of project.steps) {
    const inputs = manifest?.steps?.[step]?.inputs;
    if (!inputs) return { unknown: `step ${step} has no readable inputs` };
    const held = holderIn(inputs, `step ${step}'s inputs`);
    if (held) return held;
  }
  return {};
}

function changedMembers(before, after) {
  const names = [];
  for (const part of new Set([...Object.keys(before.global), ...Object.keys(after.global)])) {
    if (before.global[part] !== after.global[part]) names.push(part);
  }
  for (const name of new Set([...Object.keys(before.members), ...Object.keys(after.members)])) {
    if (!(name in before.members)) names.push(`+${name}`);
    else if (!(name in after.members)) names.push(`-${name}`);
    else if (before.members[name] !== after.members[name]) names.push(name);
  }
  return names.length > 3 ? `${names.slice(0, 3).join(', ')} and ${names.length - 3} more` : names.join(', ');
}

export function recipeIntegrationBase(root, commit, run) {
  for (const ref of ['origin/dev', 'dev']) {
    const base = memoRead(root, ['merge-base', commit, ref], run)?.trim();
    if (base) return base;
  }
  return null;
}

/**
 * The shadow line for one gate, or null when there is nothing to say: off, not a root-just
 * project, no key computed, or the justfile unchanged since the integration base. `material` is
 * the closure material gateEvidence hashed and `dirty` its working-tree verdict (both read only);
 * `base` overrides the comparison commit, otherwise the merge base of `commit` with origin/dev
 * (else dev). The base and both justfile blob ids are read once per process. Never throws, and
 * never runs past its budget: every failure is part of the line.
 */
export function recipeKeyShadow(project, { root, commit, material, dirty = false, env = process.env, spawn = spawnSync, base = null, justBin = null }) {
  try {
    if (recipeKeyMode(env) === 'off' || project.run?.kind !== 'root-just' || !material) return null;
    const stopped = () => {
      if (budget.announced) return null;
      budget.announced = true;
      return `stopped: the shadow's ${budget.totalMs / 1000} s budget for this run is spent; no further recipe-key lines`;
    };
    if (budget.exhausted) return stopped();
    const run = budgeted(spawn);
    const since = base || recipeIntegrationBase(root, commit, run);
    if (budget.exhausted) return stopped();
    if (!since) {
      if (noBaseAnnounced) return null;
      noBaseAnnounced = true;
      return 'neither origin/dev nor dev resolves here, so there is no base to compare the justfile with this run';
    }
    const blobNow = blobAt(root, commit, run);
    const blobBefore = blobAt(root, since, run);
    if (budget.exhausted) return stopped();
    if (!blobNow || !blobBefore || blobNow === blobBefore) return null;
    const head = `justfile changed since ${String(since).slice(0, 9)}`;
    const after = recipeClosureAt(root, commit, project.run.recipe, { env, justBin, run });
    const before = recipeClosureAt(root, since, project.run.recipe, { env, justBin, run });
    if (budget.exhausted) return stopped();
    const missing = after.why || before.why;
    if (missing) return `${head}; no recipe closure (${missing}) — the whole-file key stands`;
    if (after.digest !== before.digest) return `${head}, recipe closure changed (${changedMembers(before, after)})`;
    const options = { env, justBin, run, project };
    const oldInventory = gateMachineryInventoryAt(root, since, project.run.recipe, options);
    const newInventory = gateMachineryInventoryAt(root, commit, project.run.recipe, options);
    if (budget.exhausted) return stopped();
    const closed = oldInventory.digest && newInventory.digest;
    const changed = closed ? oldInventory.digest !== newInventory.digest : json(oldInventory.inputs) !== json(newInventory.inputs);
    if (!oldInventory.programs.digest || !newInventory.programs.digest) {
      return `${head}, recipe text unchanged; program inventory incomplete (${newInventory.programs.unresolved[0] || oldInventory.programs.unresolved[0]})` +
        (changed ? '; known repository program inputs changed' : '');
    }
    const scope = closed ? (changed ? '; committed machinery differs' : '; committed machinery matches')
      : (changed ? '; known repository program inputs changed; shared machinery inventory incomplete' : '; shared machinery inventory incomplete');
    if (dirty !== false) return `${head}, recipe closure unchanged; the working tree is dirty or unknown, so no claim about the key is made`;
    const parsed = typeof material === 'string' ? JSON.parse(material) : material;
    const other = recipeOtherHolder(project, parsed, {
      root, commit, run, directInputs: project.inputs, recipePath: 'justfile',
    });
    if (budget.exhausted) return stopped();
    if (other.unknown) return `${head}, recipe closure unchanged; whether another piece of the key holds the justfile cannot be told (${other.unknown})`;
    if (other.holder) return `${head}, recipe closure unchanged, but ${other.holder} also holds the justfile — the justfile still moves this key${scope}`;
    return `${head}, recipe closure unchanged — the recipe file would not have moved this key${scope}`;
  } catch (error) {
    return `recipe closure unavailable (${String(error?.message || error).split('\n')[0]})`;
  }
}
