#!/usr/bin/env node
// registry-map.mjs — what the builds take from outside, read from the tracked files.
//
//   node scripts/ci/registry-map.mjs [--json] [--root <dir>]
//
// A reading, made when asked: no network, nothing written, no committed output. It says what a
// file asks for and how firmly the file pins it. It never says that a supplier answers, that a
// peer holds the bytes, or that anything could be recovered.
//
// It does not repeat bridges/cargo (cargo metadata of one workspace) or `epr artifact describe`
// (the method that builds one of our binaries): those start from a build, this starts from the
// suppliers.
//
// Rules for a reader of the rows:
//   kind        lookup means the supplier is only asked (a manifest, a published version)
//   pin         digest      the file names the bytes (checksum, integrity, commit, image digest). A
//                           checksum whose failure the script ignores is not one; whether a plain check
//                           stops the script (set -e) is not judged
//               version     a full version or commit in the name; the supplier could still replace it
//               moving      a name that is expected to change (latest, a branch, a partial version)
//               none        the file names no version at all
//               unresolved  a version is there, but it is built from a variable; also under notRead
//   digest      the supplier's own digest under its own algorithm label; never our BLAKE3 address
//   selectedBy  manifest steps that list a file of this row as an input: a change there runs the
//               step. It does not say that the step takes the item.
//   namedFrom   Jenkinsfiles that name such a file, directly or through scripts. Whether the line
//               runs is not judged. Empty means no such path was found, not that no build uses it:
//               calls through just, pnpm, cargo and Node programs are not followed.
//   fromVariable  the name was filled in from a literal in the same file; a caller may override it
//   scope, required, stage: "unknown" unless the file itself says it
// Doubt goes one way: a line too many (a comment at the end of a line is read as code) rather than
// a thing lost, and "version" or less rather than "digest".
import { execFileSync } from 'node:child_process';
import { existsSync, lstatSync, readFileSync, realpathSync } from 'node:fs';
import { basename, dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const UNKNOWN = 'unknown';

/** Test inputs name invented suppliers, and documents keep copies of old scripts. Left out by name, and listed. */
export const isLeftOut = path =>
  /^genesis\/docs\/|(^|\/)(fixtures|__fixtures__|testdata|__tests__)\//.test(path) || /\.test\.[a-z]+$|-test\.groovy$/.test(path);

// One name per kind of file; the first match wins. `null` means the program does not read it.
function kindOf(path) {
  const name = basename(path);
  if (/^(Cargo\.(lock|toml)|pnpm-lock\.yaml|flake\.(lock|nix)|\.gitmodules|\.nvmrc|\.npmrc|package\.json|build-manifest\.json)$/.test(name)) return name;
  if (/^(package-lock\.json|npm-shrinkwrap\.json|[\w-]+\.lock|bun\.lockb|go\.(sum|mod)|requirements[^/]*\.txt|pyproject\.toml|Pipfile|Gemfile|\.tool-versions|mise\.toml|(GNU)?[Mm]akefile|[^/]+\.(mk|nix|gradle|gradle\.kts)|(kustomization|Chart)\.ya?ml)$/.test(name)) return 'file without a parser';
  if (/^rust-toolchain(\.toml)?$/.test(name)) return 'rust-toolchain';
  if (name === '.node-version') return '.nvmrc';
  if (/(^|\/)\.cargo\/config(\.toml)?$/.test(path)) return '.cargo/config.toml';
  if (name.endsWith('.json')) return 'other JSON';
  if (/\.(md|mjs|js|ts|py|feature)$/.test(name)) return null;
  if (/^(Dockerfile|Containerfile)([.-]|$)|\.(Dockerfile|Containerfile)$/i.test(name)) return 'Dockerfile';
  if (/^Jenkinsfile|\.?Jenkinsfile$/.test(name) || name.endsWith('.groovy')) return 'Jenkinsfile';
  if (/^devfile.*\.ya?ml$/.test(name)) return 'devfile';
  if (/^\.github\/workflows\/.*\.ya?ml$/.test(path)) return 'GitHub workflow';
  if (/\.ya?ml$/.test(name)) return 'other YAML';
  if (/^\.?justfile$/i.test(name) || name.endsWith('.just')) return 'justfile';
  if (/\.(sh|bash)$/.test(name)) return 'shell script';
  if (!name.includes('.')) return 'shell script'; // kept only with a shell first line
  return null;
}

/** Tracked files as `{mode, oid, path}`. The caller's GIT_* variables would point at another checkout. */
function tracked(dir) {
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')));
  const git = args => execFileSync('git', ['-C', dir, ...args], { env, encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'pipe'] });
  const files = git(['ls-files', '-s', '-z']).split('\0').filter(Boolean).map(entry => {
    const tab = entry.indexOf('\t');
    const [mode, oid] = entry.slice(0, tab).split(' ');
    return { mode, oid, path: entry.slice(tab + 1) };
  });
  return { files, head: () => git(['rev-parse', 'HEAD']).trim() };
}

// ── suppliers ────────────────────────────────────────────────────────────────

const HOSTS = [
  [/(^|\.)crates\.io$/, 'crates.io'],
  [/(^|\.)npmjs\.(org|com)$/, 'npmjs'],
  [/^harbor\.ethosengine\.com$/, 'Harbor'],
  [/^jenkins\.ethosengine\.com$/, 'Jenkins artifacts'],
  [/(^|\.)cachix\.org$|^cache\.nixos\.org$/, 'Nix caches'],
  [/^(static|sh|win)\.(rust-lang\.org|rustup\.rs)$/, 'static.rust-lang.org'],
  [/^(pypi\.org|files\.pythonhosted\.org)$/, 'PyPI'],
  [/^nodejs\.org$/, 'Node and corepack'],
  [/^raw\.githubusercontent\.com$/, 'GitHub raw files'],
];

// A login in an address is not the supplier's name, and may be a secret.
const noLogin = text => text?.replace(/(:\/\/)[^/\s"'?#]+@/g, '$1') ?? null;
/** `github.com/a/b` for each way of writing that repository, git@github.com:a/b.git too. */
const repoName = url => noLogin(url).replace(/^[\w.-]+@([^:/]+):/, '$1/').replace(/^[a-z+]+:\/\/|\.git$/g, '');

export function supplierOfUrl(url) {
  const m = /^(?:[a-z+]+:\/\/)?(?:[^/]*@)?([^/:@]+)(?::\d+)?([/:].*)?$/i.exec(url);
  if (!m) return UNKNOWN;
  const host = m[1].toLowerCase(), path = m[2] ?? '/';
  if (host === 'nexus.ethosengine.com') {
    const repo = /\/repository\/([^/]+)/.exec(path)?.[1] ?? '';
    if (/^cargo/.test(repo)) return 'Nexus cargo';
    if (/^npm/.test(repo)) return 'Nexus npm';
    return repo ? `Nexus ${repo}` : 'Nexus';
  }
  if (host === 'github.com') return /\/releases\//.test(path) ? 'GitHub releases' : 'GitHub git';
  return HOSTS.find(([pattern]) => pattern.test(host))?.[1] ?? host;
}

/** `host/name:tag@digest` in parts. A reference with no host is Docker Hub's, by Docker's own rule. */
export function parseImage(ref) {
  const [named, digest = null] = ref.split('@');
  const flat = named.replace(/\$\{[^}]*\}/g, v => '$'.repeat(v.length)); // `${V:-1}` holds a colon of its own
  const slash = flat.lastIndexOf('/'), colon = flat.lastIndexOf(':');
  const tag = colon > slash ? named.slice(colon + 1) : null;
  const full = colon > slash ? named.slice(0, colon) : named;
  const first = full.split('/')[0];
  const host = full.includes('/') && /[.:]|^localhost$/.test(first) ? first : null;
  const supplier = !host || host === 'docker.io' ? 'Docker Hub' : supplierOfUrl(host);
  return { supplier, host, name: full, tag, digest };
}

const OPEN = /\$|PLACEHOLDER|\{\{|<[A-Za-z_-]+>|^$/; // text a build fills in later

// Names a publisher keeps moving. A nightly with its date is one publication.
const MOVES = /latest|continuous|nightly(?!-\d{4}-\d\d-\d\d)|(^|-)(dev|main|master|stable|edge|canary|rolling|snapshot|head|tip)($|-)/i;

/**
 * How firmly a tag or version names something. Partial versions and ranges move: node:24 is a new
 * image next month. A release tag is one publication, however short its number.
 */
export function pinOf(text, release = false) {
  if (text == null) return 'none';
  if (OPEN.test(text)) return 'unresolved';
  if (MOVES.test(text) || /^[~^<>!]|[*|,\s]/.test(text)) return 'moving';
  if (/\d+\.\d+\.\d+/.test(text) || /^(sha-)?[0-9a-f]{7,40}$/.test(text) || /-[0-9a-f]{12,40}$/.test(text) || /\d{4}-\d\d-\d\d/.test(text)) return 'version';
  return release && /\d/.test(text.replace(/x86[_-]64|[a-z]+64|i\d86/g, '')) ? 'version' : 'moving';
}
const isCommit = text => /^[0-9a-f]{40}$/.test(text ?? '');

/** Built or published by this project: its registry projects, npm scopes and forge organisation. */
function isFirstParty({ supplier, name, source }) {
  if (supplier === 'Nexus cargo' || supplier === 'Jenkins artifacts') return true; // both hold only our own output
  if (/^@(elohim|ethosengine)\//.test(name)) return true;
  return /harbor\.ethosengine\.com\/|github\.com\/ethosengine\/|githubusercontent\.com\/ethosengine\//.test(`${source ?? ''} ${name}`);
}

// ── text helpers ─────────────────────────────────────────────────────────────

const COMMENT = kind => (kind === 'Jenkinsfile' ? /^\s*(\/\/|\/?\*|#)/ : /^\s*#/);

/**
 * Variables with exactly one literal value in the file. Two values, one computed by a command, or a
 * name that a loop, a read or a += sets, mean the file does not say which is used: null, left open.
 */
export function literals(lines) {
  const seen = new Map();
  const add = (name, value) => seen.set(name, (seen.get(name) ?? new Set()).add(value));
  for (const whole of lines) {
    // An example said to a person sets nothing; the commands after it do.
    const line = whole.replace(/^\s*[@-]?(echo|printf)\b(?!\s+-v)(?:"(?:[^"\\]|\\.)*"|'[^']*'|\\.|[^;&|"'\\])*/, '');
    if (line !== whole && /^["']/.test(line)) continue; // its text runs on to the next line
    for (const m of line.matchAll(/\bfor\s*\(?\s*(?:\w+\s+)?(\w+)\s+in\b|\b(\w+)\+=|\bprintf\s+-v\s+(\w+)/g)) add(m[1] ?? m[2] ?? m[3], null);
    for (const m of line.matchAll(/(?:^|[;|&({!]|\b(?:while|until|if|do|then|sudo|IFS=\S*))\s*(?:read|mapfile|readarray|unset)\s([^;|<&]*)/g)) for (const name of m[1].match(/\w+/g) ?? []) add(name, null);
    for (const m of line.matchAll(/(?<![\w$.{"'-])([A-Za-z_]\w*)(\s*[?:]?=(?![=~])\s*)("[^"]*"|'[^']*'|[^\s;)]+)/g)) {
      const name = m[1];
      let value = m[3].replace(/^(["'])(.*)\1$/, '$2');
      const own = new RegExp(`^\\$\\{${name}:?-(.*)\\}$`).exec(value);
      if (own) value = own[1];
      // `x = y` with spaces is Groovy or just: an unquoted right side there is an expression.
      if (/\$\(|`/.test(value) || value === '' || (/\s/.test(m[2]) && !/^["']/.test(m[3]))) value = null;
      add(name, value);
    }
  }
  return new Map([...seen].map(([name, values]) => [name, values.size === 1 ? [...values][0] : null]));
}

export function expand(text, vars) {
  for (let i = 0; i < 4 && text.includes('$'); i++) {
    const next = text.replace(/\\?\$\{(\w+)(?::?-([^{}]*))?\}|\\?\$([A-Za-z_]\w*)/g,
      (all, braced, fallback, bare) => {
        const value = vars.get(braced ?? bare); // null: the file sets it, to something it does not say
        return value === null ? all : value ?? (fallback || all);
      });
    if (next === text) break;
    text = next;
  }
  return text;
}

/**
 * Command lines with comments gone, continuations joined and literal variables filled in. Each keeps
 * the line its parts came from. Text a script only prints (a `cat <<EOF` help block) is counted.
 */
function statements(raw, kind, counts, gitlinks) {
  const comment = COMMENT(kind);
  const plain = line => line
    // `${name:?message}` is `${name}` to a reader, and its message would break the words apart.
    .replace(/\$\{(\w+):(?:\?[^}]*|-)\}/g, '${$1}')
    // A tag cut from a submodule's commit is as good as written out: the commit is in this tree.
    .replace(/\$\(git rev-parse "?HEAD:([\w./-]+)"?\s*\|\s*cut -c1-(\d+)\)/g, (all, path, length) => gitlinks.get(path)?.slice(0, Number(length)) ?? all);
  const lines = raw.map(line => (comment.test(line) ? '' : plain(line)));
  if (kind !== 'Dockerfile') {
    for (let i = 0, end = null; i < lines.length; i++) {
      if (end) {
        if (raw[i].trim() === end) end = null;
        else if (lines[i].trim()) { lines[i] = ''; counts.printed++; }
        continue;
      }
      const m = /\bcat\b[^|<]*<<-?\s*\\?['"]?(\w+)['"]?/.exec(lines[i]);
      // Sent to a file or a command it is used, not said.
      const used = m && /\|\s*\w|>\s*(?!&)["'$\w/]/.test(lines[i].replace(/<<.*?\w+['"]?/, ''));
      if (m && !used && raw.some((text, j) => j > i && text.trim() === m[1])) end = m[1];
    }
  }
  const vars = literals(lines);
  const out = [];
  for (let i = 0; i < lines.length; i++) {
    if (!lines[i].trim()) continue;
    const statement = { text: '', original: '', starts: [] };
    for (;; i++) {
      const more = /\\+\s*$/.test(lines[i]);
      const part = lines[i].replace(/\\+\s*$/, ' ');
      statement.starts.push([statement.text.length, i + 1]);
      statement.text += `${expand(part, vars)} `;
      statement.original += `${part} `;
      if (i + 1 >= lines.length || (!more && !(statement.starts.length > 1 && !lines[i].trim()))) break;
    }
    out.push(statement);
  }
  return out;
}

const lineAt = (statement, at) => statement.starts.findLast(([from]) => from <= at)[1];

const SAYS = /^\s*(?:(?:RUN|then|do|else|if|!)\s+)*[@-]?(echo|printf|error|say|log|warn|die|fail)\b(?!=)/;
// Text that goes on to a program that acts on it is not only said.
const ACTED_ON = /\|\s*(?:sudo\s+)?(?:(?:ba|da|z)?sh|kubectl|docker|nerdctl)\b|>\s*["']?[^\s&|;]*(?:Dockerfile|\.(?:sh|ya?ml|toml))\b/;
const SPLIT = /&&|\|\||[;|(]|(?<!\$)\{|\bthen\b|\bdo\b|\belse\b/;

/**
 * Where a match stands. `printed`: in the words of an echo, said to a person, not run; `$(...)` in them
 * runs. `inside`: the quote around the whole command, as in Groovy's sh "...", or ''.
 */
function standing(text, at) {
  const outer = [];
  let quote = '', start = 0, found = 0, inside = '';
  for (let i = 0; i < text.length; i++) {
    if (i === at) { found = start; inside = quote; }
    const c = text[i];
    if (quote === "'") { if (c === "'") quote = ''; }
    else if (c === '\\') i++;
    else if (c === '`') start = i + 1;
    else if (c === '$' && text[i + 1] === '(') { outer.push([start, quote]); quote = ''; start = ++i + 1; }
    else if (quote) { if (c === quote) quote = ''; }
    else if (c === '"' || c === "'") quote = c;
    else if (c === ')' && outer.length) [start, quote] = outer.pop();
    else if (/[;|{(]/.test(c) || (c === '&' && text[i - 1] !== '>')) start = i + 1;
  }
  // A quote left open belongs to another line: then the separators count wherever they stand.
  const command = quote ? text.slice(0, at).split(SPLIT).pop() : text.slice(found, at);
  return { printed: SAYS.test(command) && !ACTED_ON.test(text.slice(at)), inside: quote ? '' : inside };
}

const words = text => (text.match(/(?:"[^"]*"|'[^']*'|[^\s"'])+/g) ?? []).map(w => w.replace(/["'\\]|,$/g, '')).filter(Boolean);
/** The rest of a command: up to the next one, a comment, or the closing quote it stands `inside`. */
function upToEnd(text, inside) {
  let quote = '', i = 0;
  for (; i < text.length; i++) {
    const c = text[i];
    if (c === '\\') i++;
    else if (quote) { if (c === quote) quote = ''; }
    else if (c === inside || (c === '#' && /\s/.test(text[i - 1] ?? ' '))) break;
    else if (c === '"' || c === "'") quote = c;
  }
  return text.slice(0, i).split(/&&|\|\||[;|)]|\s\d?>/)[0];
}
/** The one command around a match. */
const commandAt = (text, at) => text.slice(0, at).split(SPLIT).pop() + text.slice(at).split(/&&|\|\||[;|]/)[0];

/** Words that are neither options nor the value of one. With `flags`, an option in neither list gives nothing: it may take a value. */
function operands(rest, valued, flags = null) {
  const out = [], list = words(rest);
  for (let i = 0; i < list.length; i++) {
    if (!list[i].startsWith('-')) out.push(list[i]);
    else if (valued.test(list[i])) i++;
    else if (flags && !/=|^--?$/.test(list[i]) && !flags.test(list[i])) return [];
  }
  return out;
}
/** `tool [options] verb`, the verb in group 1. */
const call = (tool, verbs) => new RegExp(String.raw`(?<![\w-])(?:${tool})(?:\s+-[^\s;|&]+(?:\s+(?!(?:${verbs})\b)[^\s;|&-][^\s;|&]*)?)*\s+(${verbs})(?![\w-])`, 'g');
const RUN_VALUED = /^(--(platform|name|entrypoint|env|env-file|volume|publish|workdir|network|net|user|mount|hostname|label|add-host|cap-add|cap-drop|memory|cpus|restart|timeout|pull|security-opt|device|ulimit|tmpfs|shm-size|namespace|output|config|registry-config|username|password)|-[vepwuhlmcno])$/;
const RUN_FLAGS = /^(--(rm|init|privileged|read-only|quiet|tty|interactive|detach|all-tags|plain-http|insecure|debug|verbose|descriptor|allow-path-traversal)|-[aditqPT]+)$/;
const CARGO_VALUED = /^(--(version|vers|root|path|git|rev|tag|branch|features|target|target-dir|bin|example|profile|jobs|config|install-path)|-[FjZ])$/;
const NPM_VALUED = /^(--(registry|prefix|tag|workspace|filter|loglevel|cache|userconfig|dir|reporter)|-[wFC])$/;
const PIP_VALUED = /^(--(requirement|constraint|target|prefix|root|editable|python-version|platform|cache-dir|proxy|timeout|retries)|-[rcte])$/;

const glob = pattern => new RegExp(`^${pattern.split(/(\*\*\/|\*\*|\*|\?)/).map(part => ({ '**/': '(?:.*/)?', '**': '.*', '*': '[^/]*', '?': '[^/]' }[part] ?? part.replace(/[.+^${}()|[\]\\]/g, '\\$&'))).join('')}$`);

// A URL that names a file to keep, as against an address a script probes or posts to.
const FILE_URL = /\/releases\/(latest\/)?download\/|\/artifact\/|\/repository\/github-releases-proxy\/.*\/download\/|\/archive\/|\.(tar\.\w+|tgz|zip|sh|AppImage|whl|deb|rpm|gz|xz|bz2|zst|js|css|woff2?|ttf|happ|dna|wasm|onnx|gguf|exe|dmg|pkg)([?#].*)?$|\/css2?\?family=/i;
// Our own running services are the product, not a supplier; the rest are local or reserved names.
const NOT_A_SUPPLIER = /^(localhost|\[|\d+\.\d+\.\d+\.\d+|[^.]+$)|(^|\.)(elohim\.host|local|svc|test|invalid|localhost|example(\.\w+)?)$/;

const IMAGE_IN_JSON = /"[^"\s]+@sha256:[0-9a-f]{64}"/;
// An image on a registry this project uses, with its tag or digest, wherever a script writes it.
const FILLED = String.raw`(?:[\w.-]|\$\{[^}]*\}|\$\w+)+`;
const IMAGE_REF = new RegExp(String.raw`(?<![\w/.])(?:harbor\.[\w.-]+|ghcr\.io|quay\.io|docker\.io|gcr\.io|registry\.k8s\.io|mcr\.microsoft\.com)(?:/${FILLED})+(?::${FILLED}(?:@sha256:[0-9a-f]{64})?|@sha256:[0-9a-f]{64})`, 'g');

// ── the reading ──────────────────────────────────────────────────────────────

export function readMap(root) {
  const rows = new Map(), notRead = [], registries = [], excluded = [], steps = [];
  const filesRead = {}, counts = { printed: 0, npx: 0, inTreeCrates: 0, inTreeNpm: 0 }, gitlinks = new Map();
  const skip = (file, line, what, reason, supplier = null) => notRead.push({ file, line, what: noLogin(String(what)).trim().slice(0, 200), reason, supplier });

  // One row per thing taken; every place that takes it is a file entry on that row.
  const take = (row, use) => {
    const full = { version: null, digest: null, ...row, source: noLogin(row.source) };
    if (full.pin === 'unresolved' && !notRead.some(n => n.file === use.path && n.line === use.line)) skip(use.path, use.line, `${full.name} ${full.version ?? ''}`, 'version built from a variable', full.supplier);
    const id = JSON.stringify([full.supplier, full.kind, full.name, full.version, full.digest, full.source, full.pin]);
    let kept = rows.get(id);
    if (!kept) rows.set(id, kept = { ...full, firstParty: isFirstParty(full), selectedBy: [], namedFrom: [], files: [] });
    let entry = kept.files.find(f => f.path === use.path && f.stage === (use.stage ?? UNKNOWN));
    if (!entry) {
      kept.files.push(entry = { path: use.path, lines: [], stage: use.stage ?? UNKNOWN, scope: use.scope ?? UNKNOWN, required: use.required ?? UNKNOWN });
    }
    if (use.fromVariable) entry.fromVariable = true;
    if (!entry.lines.includes(use.line)) entry.lines.push(use.line);
  };

  const files = [], top = realpathSync(root);
  // A link standing in for a tracked file or directory could lead anywhere, out of the root too.
  const isLinked = path => realpathSync(join(root, path)) !== join(top, path);
  const collect = (dir, prefix) => {
    const listing = tracked(dir);
    for (const file of listing.files) {
      const path = prefix + file.path;
      if (file.mode !== '160000') { files.push({ ...file, path }); continue; }
      // Without its own .git an empty submodule directory would answer for the parent repository.
      const at = join(root, path);
      files.push({ ...file, path, submodule: true });
      gitlinks.set(path, file.oid);
      if (!existsSync(join(at, '.git'))) { skip(path, null, `submodule at ${file.oid}`, 'not checked out: what it takes itself is not in this reading'); continue; }
      try {
        if (isLinked(path)) throw new Error('a link stands in its place');
        const head = tracked(at).head();
        if (head !== file.oid) skip(path, null, `submodule at ${head}`, `checked out at another commit than the pin ${file.oid}; its files were read as they are`);
        collect(at, `${path}/`);
      } catch (error) { skip(path, null, `submodule at ${file.oid}`, `not readable: ${error.message.split('\n')[0]}`); }
    }
  };
  collect(root, '');

  const tree = new Set(files.map(f => f.path)), byKind = {};
  for (const file of files) {
    let kind = file.submodule ? null : kindOf(file.path);
    if (!kind) continue;
    if (isLeftOut(file.path)) { excluded.push(file.path); continue; }
    const at = join(root, file.path);
    try {
      // A link needs no reading when its target is tracked: that has an entry under its own name.
      if (file.mode === '120000' && ((kind === 'shell script' && !file.path.endsWith('sh')) || tree.has(relative(top, realpathSync(at))))) continue;
      const stat = lstatSync(at);
      if (!stat.isFile() || isLinked(file.path)) throw new Error('a link, or no regular file, stands in its place');
      if (stat.size > 64 << 20) throw new Error('larger than 64 MiB');
      file.text = readFileSync(at, 'utf8').replaceAll('\r\n', '\n');
    } catch (error) { skip(file.path, null, kind, `not readable: ${error.code ?? error.message}`); continue; }
    if (kind === 'shell script' && !/\.(sh|bash)$/.test(file.path) && !/^#!.*\b(ba|da|z)?sh\b/.test(file.text)) continue;
    if (kind === 'other YAML') {
      if (!/^\s*(- )?image:/m.test(file.text)) continue;
      kind = 'YAML with images';
    }
    if (kind === 'other JSON') {
      if (!IMAGE_IN_JSON.test(file.text)) continue;
      kind = 'JSON with image digests';
    }
    file.kind = kind;
    file.lines = file.text.split('\n');
    filesRead[kind] = (filesRead[kind] ?? 0) + 1;
    (byKind[kind] ??= []).push(file);
  }
  const each = (kind, read) => { for (const file of byKind[kind] ?? []) read(file); };
  const json = file => {
    try { return JSON.parse(file.text); } catch (error) { skip(file.path, null, basename(file.path), `not valid JSON: ${error.message}`); return null; }
  };

  // ── registries first: the lockfiles below lean on them ──
  each('build-manifest.json', file => {
    const manifest = json(file);
    if (!manifest) return;
    for (const [name, step] of Object.entries(manifest.steps ?? {})) {
      const globs = [step?.inputs?.sources, step?.inputs?.buildProcess].flat().filter(g => typeof g === 'string').map(glob);
      steps.push({ step: `${manifest.pipeline}/${name}`, match: path => globs.some(g => g.test(path)) });
    }
  });
  const npmScopes = new Map();
  let npmDefault = null;
  each('.npmrc', file => file.lines.forEach((text, i) => {
    const m = /^\s*(?:(@[^:\s]+):)?registry\s*=\s*(\S+)/.exec(text);
    if (!m) return;
    registries.push({ file: file.path, line: i + 1, name: m[1] ?? 'default', url: noLogin(m[2]), supplier: supplierOfUrl(m[2]) });
    if (dirname(file.path) !== '.') skip(file.path, i + 1, text, 'a nested .npmrc is listed as a registry, not applied to the lockfile');
    else if (m[1]) npmScopes.set(m[1], m[2]);
    else npmDefault = m[2];
  }));
  each('.cargo/config.toml', file => {
    let section = '';
    file.lines.forEach((text, i) => {
      section = /^\s*\[([^\]]+)\]/.exec(text)?.[1] ?? section;
      const index = /^\s*(index|registry)\s*=\s*"([^"]+)"/.exec(text);
      if (index && /^(registries|source)\b/.test(section)) {
        const url = index[2].replace(/^sparse\+/, '');
        registries.push({ file: file.path, line: i + 1, name: section, url: noLogin(url), supplier: supplierOfUrl(url) });
      }
      // Cargo.lock keeps naming the original source, so the rows would hide the mirror.
      if (/^\s*replace-with\s*=/.test(text)) skip(file.path, i + 1, `[${section}] ${text}`, 'source replacement is not applied: crate rows show the source in Cargo.lock');
    });
  });

  // ── lockfiles ──
  const inTree = new Map(); // crate name -> directories of the locks that hold it
  each('Cargo.lock', file => {
    if (!/^version = \d+/m.test(file.text) || /^(<<<<<<<|>>>>>>>)/m.test(file.text)) return skip(file.path, null, 'Cargo.lock', 'not a lockfile this program can read');
    let entry = null;
    const done = () => {
      if (!entry) return;
      if (!entry.name || !entry.version) skip(file.path, entry.line, '[[package]]', 'package without a name or version');
      else if (!entry.source) { counts.inTreeCrates++; inTree.set(entry.name, [...inTree.get(entry.name) ?? [], dirname(file.path)]); } // a path dependency or the workspace itself
      else {
        const [, type, url] = /^(registry|sparse|git)\+(.*)$/.exec(entry.source) ?? [];
        const row = { name: entry.name, version: entry.version, source: entry.source };
        if (type === 'git') {
          const commit = url.split('#')[1];
          take({ ...row, supplier: supplierOfUrl(url), kind: 'git', digest: isCommit(commit) ? `git-commit:${commit}` : null, pin: isCommit(commit) ? 'digest' : 'moving' }, { path: file.path, line: entry.line });
        } else if (type) {
          const supplier = url === 'https://github.com/rust-lang/crates.io-index' ? 'crates.io' : supplierOfUrl(url);
          take({ ...row, supplier, kind: 'crate', digest: entry.checksum ? `sha256:${entry.checksum}` : null, pin: entry.checksum ? 'digest' : 'version' }, { path: file.path, line: entry.line });
        } else skip(file.path, entry.line, `${entry.name} ${entry.source}`, 'unknown kind of source');
      }
      entry = null;
    };
    file.lines.forEach((text, i) => {
      if (text.startsWith('[')) { done(); if (text.startsWith('[[package]]')) entry = { line: i + 1 }; return; }
      const m = /^(name|version|source|checksum) = "(.*)"$/.exec(text);
      if (entry && m) entry[m[1]] = m[2];
    });
    done();
  });

  // A crate is covered by the nearest lock above it that holds its name, or by any lock when only one
  // crate has that name. Any other resolves afresh each time.
  const crateName = file => /^\s*\[package\][^[]*?^\s*name\s*=\s*"([^"]+)"/m.exec(file.text)?.[1] ?? null;
  const named = Map.groupBy(byKind['Cargo.toml'] ?? [], crateName);
  const locks = new Set((byKind['Cargo.lock'] ?? []).map(f => dirname(f.path)));
  const lockAbove = file => (inTree.get(crateName(file)) ?? []).filter(lock => lock === '.' || file.path.startsWith(`${lock}/`)).sort((a, b) => b.length - a.length)[0];
  each('Cargo.toml', file => {
    const name = crateName(file), dir = dirname(file.path), holders = inTree.get(name) ?? [], lock = lockAbove(file);
    // Two crates of one name under a lock that holds it once: the lock does not say which it means.
    const shared = lock && named.get(name).filter(f => lockAbove(f) === lock).length > holders.filter(l => l === lock).length;
    if (name ? (lock && !shared) || (holders.length && named.get(name).length === 1) : locks.has(dir)) return;
    let section = '', count = 0;
    const git = [];
    file.lines.forEach((text, i) => {
      section = /^\s*\[+([^\]]+)\]/.exec(text)?.[1] ?? section;
      const wants = /(^|\.)(dev-|build-)?dependencies(\.|$)/.test(section);
      if (!wants && !/^patch\b/.test(section)) return;
      if (wants && (/dependencies$/.test(section) ? /^\s*[\w-]+(\.\w+)?\s*=/.test(text) : /^\s*\[/.test(text))) count++;
      const url = /\bgit\s*=\s*"([^"]+)"/.exec(text)?.[1];
      const [, how, ref = null] = /\b(rev|branch|tag)\s*=\s*"([^"]+)"/.exec(text) ?? [];
      if (url) git.push([{ supplier: supplierOfUrl(url), kind: 'git', name: repoName(url), version: ref, source: url,
        digest: isCommit(ref) ? `git-commit:${ref}` : null, pin: isCommit(ref) ? 'digest' : how && how !== 'branch' ? pinOf(ref) : 'moving' }, { path: file.path, line: i + 1 }]);
    });
    if (count) skip(file.path, null, `${name ?? 'workspace'}: ${count} dependencies`, shared ? 'the lock above holds fewer crates of this name than there are: only its git sources have rows' : 'crate or workspace without a tracked Cargo.lock: only its git sources have rows', 'crates.io');
    for (const [row, use] of git) take(row, use);
  });

  const importers = new Set();
  each('pnpm-lock.yaml', file => {
    const version = /^lockfileVersion: '?([\d.]+)/m.exec(file.text)?.[1];
    if (!version?.startsWith('9')) return skip(file.path, null, 'pnpm-lock.yaml', `lockfile version ${version ?? 'missing'}; this program reads version 9`);
    const packages = new Map(), demanded = new Set(), optional = new Set();
    let section = '', key = null;
    file.lines.forEach((text, i) => {
      if (/^\S/.test(text)) { section = text.split(':')[0]; key = null; return; }
      const head = /^ {2}(?! )'?(.+?)'?:( \{\})?$/.exec(text);
      if (head) {
        key = head[1];
        if (section === 'importers') importers.add(join(dirname(file.path), key));
        if (section === 'packages') packages.set(key, { line: i + 1 });
        if (section === 'snapshots') { key = `${i}\0${key.replace(/\(.*$/, '')}`; demanded.add(key); } // peers in brackets make several copies
        return;
      }
      if (section === 'packages' && key && /^ {4}resolution:/.test(text)) packages.get(key).resolution = text;
      if (section === 'snapshots' && key && /^ {4}optional: true/.test(text)) optional.add(key);
    });
    if (!packages.size) skip(file.path, null, 'pnpm-lock.yaml', 'no package found in it');
    // The lockfile marks a package optional only when nothing requires it; one plain copy is a demand.
    const needed = new Set([...demanded].filter(k => !optional.has(k)).map(k => k.split('\0')[1]));
    const known = new Set([...demanded].map(k => k.split('\0')[1]));
    for (const [id, { line, resolution = '' }] of packages) {
      const at = id.lastIndexOf('@'), name = id.slice(0, at), v = id.slice(at + 1);
      const field = f => new RegExp(`\\b${f}: ([^,}\\s]+)`).exec(resolution)?.[1] ?? null;
      const use = { path: file.path, line, required: !known.has(id) ? UNKNOWN : needed.has(id) ? 'required' : 'optional' };
      if (/type: directory|\bdirectory:/.test(resolution)) { counts.inTreeNpm++; continue; }
      const tarball = field('tarball'), integrity = field('integrity'), commit = field('commit');
      if (commit) { take({ supplier: supplierOfUrl(field('repo') ?? ''), kind: 'git', name, version: v, source: field('repo'), digest: `git-commit:${commit}`, pin: 'digest' }, use); continue; }
      if (!integrity && !tarball) { skip(file.path, line, id, 'no resolution this program can read'); continue; }
      const registry = npmScopes.get(name.split('/')[0]) ?? npmDefault ?? 'https://registry.npmjs.org/';
      take({ supplier: supplierOfUrl(tarball ?? registry), kind: 'npm', name, version: v,
        source: tarball ?? `${registry} (from .npmrc; the lockfile names no host)`,
        digest: integrity?.replace('-', ':') ?? null, pin: integrity ? 'digest' : 'version' }, use);
    }
  });
  each('file without a parser', file => skip(file.path, null, basename(file.path), 'no parser for this kind of file'));
  each('flake.lock', file => {
    const lock = json(file);
    for (const [name, node] of Object.entries(lock?.nodes ?? {})) {
      const l = node?.locked;
      if (!l) continue; // the root node
      const line = file.lines.findIndex(t => t.startsWith(`    "${name}": {`)) + 1 || null;
      const url = l.url ?? (l.owner ? `https://${l.host ?? `${l.type}.com`}/${l.owner}/${l.repo}` : null);
      if (!url) { skip(file.path, line, name, `locked input of type ${l.type}`); continue; }
      const digest = l.narHash ? `nar-${l.narHash.replace('-', ':')}` : l.rev ? `git-commit:${l.rev}` : null;
      take({ supplier: supplierOfUrl(url), kind: 'flake', name: noLogin(url).replace(/^https:\/\//, ''), version: l.rev ?? null, source: url, digest, pin: digest ? 'digest' : 'moving' }, { path: file.path, line });
    }
  });
  each('flake.nix', file => {
    const locked = tree.has(join(dirname(file.path), 'flake.lock'));
    let caches = false;
    file.lines.forEach((text, i) => {
      if (/^\s*#/.test(text)) return;
      if (/substituters/.test(text)) caches = true;
      if (caches) for (const [url] of text.matchAll(/https:\/\/[^"\s]+/g)) registries.push({ file: file.path, line: i + 1, name: 'substituter', url: noLogin(url), supplier: supplierOfUrl(url) });
      if (caches && /\]/.test(text)) caches = false;
      // With a lock beside it the lock says what is fetched; without one every run asks again.
      if (!locked) for (const [, ref] of text.matchAll(/url\s*=\s*"([^"]+)"/g)) flakeRef(ref, { path: file.path, line: i + 1 });
    });
  });
  function flakeRef(ref, use) {
    const m = /^(?:github):([^/]+\/[^/?#]+)(?:\/([^?#]+))?(?:\?ref=([^#&]+))?/.exec(ref);
    if (!m) return /^(\.|path:|\/|\$)/.test(ref) ? undefined : skip(use.path, use.line, ref, 'flake reference this program does not read');
    const rev = m[2] ?? m[3] ?? null, commit = isCommit(rev);
    return take({ supplier: 'GitHub git', kind: 'flake', name: `github.com/${m[1]}`, version: rev, source: ref, digest: commit ? `git-commit:${rev}` : null, pin: commit ? 'digest' : rev && OPEN.test(rev) ? 'unresolved' : 'moving' }, use);
  }

  // ── submodules and toolchains ──
  const declared = new Map();
  each('.gitmodules', file => {
    let entry = null;
    file.lines.forEach((text, i) => {
      if (/^\s*\[submodule/.test(text)) entry = { file: file.path, line: i + 1 };
      const m = /^\s*(path|url|branch|update)\s*=\s*(.+?)\s*$/.exec(text);
      if (!entry || !m) return;
      entry[m[1]] = m[2];
      if (m[1] === 'path') declared.set(join(dirname(file.path), m[2]), entry);
    });
  });
  const submodule = (path, use) => {
    const { url } = declared.get(path), oid = gitlinks.get(path);
    take({ supplier: supplierOfUrl(url), kind: 'git', name: repoName(url), version: oid, source: url, digest: `git-commit:${oid}`, pin: 'digest' }, use);
  };
  for (const [path, oid] of gitlinks) {
    const entry = declared.get(path);
    if (!entry?.url) { declared.delete(path); skip(path, null, `gitlink ${oid}`, 'no .gitmodules entry names where it comes from'); continue; }
    submodule(path, { path: entry.file, line: entry.line, required: entry.update === 'none' ? 'optional' : UNKNOWN });
  }
  each('rust-toolchain', file => {
    const i = file.lines.findIndex(t => /^\s*channel\s*=/.test(t));
    const channel = i < 0 ? file.text.trim() : /"([^"]+)"/.exec(file.lines[i])?.[1];
    if (!channel || /\s/.test(channel)) return skip(file.path, null, 'rust-toolchain', 'no channel found');
    return take({ supplier: 'static.rust-lang.org', kind: 'download', name: 'rust toolchain', version: channel, pin: pinOf(channel) }, { path: file.path, line: i < 0 ? 1 : i + 1 });
  });
  each('.nvmrc', file => {
    const v = file.text.trim();
    take({ supplier: 'Node and corepack', kind: 'download', name: 'node', version: v, pin: pinOf(v) }, { path: file.path, line: 1 });
  });

  // ── files that run commands or name images ──
  const image = (ref, use, kind = 'image') => {
    const p = parseImage(ref);
    if (p.name === 'scratch') return;
    if (OPEN.test(p.host ?? p.name.split('/')[0])) { skip(use.path, use.line, ref, 'image name built from a variable'); return; }
    const broken = p.digest != null && !/^sha256:[0-9a-f]{64}$/.test(p.digest);
    const open = OPEN.test(p.name) || (p.tag != null && OPEN.test(p.tag)) || broken;
    if (open) skip(use.path, use.line, ref, broken && !OPEN.test(p.digest) ? 'not a whole image digest' : 'image version built from a variable', p.supplier);
    take({ supplier: p.supplier, kind, name: p.name, version: p.tag, digest: open ? null : p.digest,
      pin: open ? 'unresolved' : p.digest ? 'digest' : p.tag ? pinOf(p.tag) : 'moving' }, use);
  };

  each('JSON with image digests', file => file.lines.forEach((text, i) => {
    for (const [ref] of text.matchAll(new RegExp(IMAGE_IN_JSON, 'g'))) image(ref.slice(1, -1), { path: file.path, line: i + 1 });
  }));

  function commands(file, kind, only = null) {
    const loose = [], taken = new Set(); // images named outside a pull, and those a command takes
    const list = only ?? statements(file.lines, kind, counts, gitlinks);
    const stages = kind === 'Jenkinsfile' ? stagesOf(file.lines) : [];
    // Every fact a use can carry is read off the file; nothing here is inferred from habit.
    const useAt = (statement, at, length) => {
      const line = lineAt(statement, at);
      const stage = stages.findLast(s => s.from <= line && line <= s.to)?.name;
      const rest = statement.text.slice(at).split(/[;\n]/)[0];
      return {
        path: file.path, line, stage, scope: scopeOf(kind, stage),
        required: /\|\|\s*(true|:)(\s|$)/.test(rest) ? 'optional' : UNKNOWN,
        fromVariable: !statement.original.includes(statement.text.slice(at, at + length)),
      };
    };
    for (const [at, s] of list.entries()) {
      const find = (pattern, act) => {
        for (const m of s.text.matchAll(pattern)) {
          const { printed, inside } = standing(s.text, m.index);
          if (printed) { counts.printed++; continue; }
          act(m, useAt(s, m.index, m[0].length), upToEnd(s.text.slice(m.index + m[0].length), m[0].includes(inside) ? '' : inside)); // `"$ORAS" pull` closes its own quote
        }
      };
      const eachWord = (rest, act, valued = /^$/) => operands(rest, valued).forEach(act);
      const note = (m, use, reason, supplier) => skip(file.path, use.line, s.text.slice(m.index), reason, supplier);
      find(/--build-arg[ =]["']?\w*IMAGE\w*=(\$[^\s"']+)/g, (m, use) => skip(file.path, use.line, m[0], 'image name built from a variable'));
      const pulled = (ref, use, kind) => { taken.add(ref); image(ref, use, kind); };

      const isAdd = /^\s*ADD\s/i.test(s.text);
      find(/https?:\/\/[^\s"'`<>)|;,\\]+/g, (m, use) => {
        const url = noLogin(m[0]), host = /^https?:\/\/([^/:]+)/.exec(url)?.[1] ?? '';
        const own = commandAt(s.text, m.index);
        if (OPEN.test(host)) { if (!/\b(curl|wget)\s/.test(own) && FILE_URL.test(url)) skip(file.path, use.line, url, 'download address built from a variable'); return; }
        if (NOT_A_SUPPLIER.test(host)) return;
        const raw = host === 'raw.githubusercontent.com' && !/\.(png|svg|jpg)$/.test(url);
        // A file named by a variable is still a file; a registry's own lookup address is a question.
        const named = isAdd ? !/\.git(#|$)/.test(url) : /\/\$\{?\w+\}?$/.test(url) && !/\/v2\/|\/repository\/cargo/.test(url);
        if (!FILE_URL.test(url) && !raw && !named) {
          // An address in a value or a label is not a request; one given to a fetching command is.
          if (isAdd || /(?<!git )\b(curl|wget|fetch\w*)\s/.test(s.text.slice(0, m.index))) skip(file.path, use.line, url, 'address that names no file: a question to the supplier, or a download without a name', supplierOfUrl(url));
          return;
        }
        const release = /\/([^/]+\/[^/]+)\/releases\/(?:latest\/)?download\/(.+)$/.exec(url);
        const npm = /^https?:\/\/[^/]+\/((?:@[^/]+\/)?([^/]+))\/-\/\2-([^/?#]+)\.tgz([?#]|$)/.exec(url);
        const job = /\/job\/(.+?)\/([^/]+)\/artifact\/(.+)$/.exec(url);
        const name = npm ? npm[1] : release ? `${release[1]}:${basename(release[2])}` : job ? `${job[1].replaceAll('/job/', '/')}:${job[3]}` : url.replace(/^https?:\/\/|\?.*/g, '');
        const version = npm ? npm[3] : release && url.includes('/releases/latest/') ? 'latest' : release ? release[2].split('/')[0] : job ? job[2]
          : raw ? url.split('/')[5] : /\d+\.\d+(\.\d+)?/.exec(url)?.[0] ?? /\/(v\d+)\//.exec(url)?.[1] ?? null;
        const digest = checksum(file, list, at, m.index, own) ?? (/(^|\s)\w+=["']?$/.test(s.text.slice(0, m.index)) ? checksumOfUses(file, list, m[0]) : null);
        const open = OPEN.test(url);
        if (open) skip(file.path, use.line, url, 'part of the address is built from a variable', supplierOfUrl(url));
        // A release tag or a /v145/ path is one publication, however short its number.
        const pin = digest ? 'digest' : version == null ? 'none' : OPEN.test(version) ? 'unresolved'
          : pinOf(version, release || /^v\d+$/.test(version));
        take({ supplier: supplierOfUrl(url), kind: job ? 'artifact' : npm ? 'npm' : 'download', name, version, source: url, digest, pin }, use);
      });
      // A download whose address never resolves; a probe that throws the body away is not one.
      find(/\b(curl|wget)\s/g, (m, use, rest) => {
        const own = commandAt(s.text, m.index), after = s.text.slice(m.index);
        const kept = (m[1] === 'wget' && !/\s(-[a-zA-Z]*O|--output-document|--spider)/.test(own)) || /\s-[a-zA-Z]*O\b|\s--remote-name\b|\s(-[a-zA-Z]*o|--output)[\s=]+(?!["']?\/dev\/null)|\s>\s*(?!&|\/dev\/null)/.test(own) || /^[^|;]*\|\s*(sudo\s+)?((ba|da|z)?sh|tar|gunzip|unzip)\b/.test(after);
        const known = [...noLogin(own).matchAll(/https?:\/\/([^/:\s"']+)/g)].some(([, host]) => !OPEN.test(host)); // the rule above has it
        if (kept && !known && /\$/.test(rest) && !/\s(-X|--request)\b|%\{http_code\}|localhost|127\.0\.0/.test(own)) note(m, use, 'download address built from a variable');
      });
      find(call('docker|nerdctl|podman|crictl|ctr|buildah', 'pull|run|create'), (m, use, rest) => {
        const [ref] = operands(rest, RUN_VALUED, RUN_FLAGS);
        if (ref) pulled(ref, use); else note(m, use, 'image name not found in the command');
      });
      find(/(?<![\w-])(oras|crane|skopeo|\$\{?ORAS\}?)["']?\s+(pull|copy|cp|manifest\s+fetch)\s/g, (m, use, rest) => {
        const ref = operands(rest, RUN_VALUED, RUN_FLAGS)[0]?.replace(/^docker:\/\//, '');
        if (ref) pulled(ref, use, /fetch/.test(m[2]) ? 'lookup' : /oras/i.test(m[1]) ? 'artifact' : 'image');
        else note(m, use, 'artifact name not found in the command');
      });
      find(/\bgit\b(?:\s+-[cC]\s+\S+)*\s+(?:clone|fetch|pull)\s/g, (m, use, rest) => {
        const url = words(rest).find(w => /^(https?|ssh|git):|^[\w.-]+@[\w.-]+:/.test(w));
        if (!url || OPEN.test(repoName(url).split('/')[0])) { if (url || /clone/.test(m[0])) note(m, use, 'repository address built from a variable, or a path'); return; }
        const branch = /\s(?:-b|--branch)[ =]+["']?([^\s"']+)/.exec(` ${rest}`)?.[1] ?? /\+?refs\/heads\/([^\s:]+)/.exec(rest)?.[1] ?? null;
        take({ supplier: supplierOfUrl(url), kind: 'git', name: repoName(url), version: branch, source: url, pin: branch && OPEN.test(branch) ? 'unresolved' : 'moving' }, use);
      });
      find(/\bsubmodule\s+update\b/g, (m, use, rest) => {
        const paths = words(rest.replace(/--(depth|jobs|reference)[ =]\S+/g, '')).filter(w => !w.startsWith('-'));
        for (const path of paths) if (declared.has(path) && gitlinks.has(path)) submodule(path, use); else skip(file.path, use.line, path, 'submodule update of a path that is no submodule here');
        if (!paths.length) skip(file.path, use.line, m[0], 'submodule update without a path: every submodule not marked update = none');
      });
      const origin = kind === 'Jenkinsfile' && /(?:\burl:|\bgit)\s*["']((?:https:|git@)[^"']+\.git|https:\/\/github\.com\/[\w.-]+\/[\w.-]+)["']/.exec(s.text)?.[1];
      if (origin) {
        const use = useAt(s, 0, 0);
        skip(file.path, use.line, origin, 'source checkout: the commit comes from the build', supplierOfUrl(origin));
        take({ supplier: supplierOfUrl(origin), kind: 'git', name: repoName(origin), source: origin, pin: 'unresolved' }, use);
      }
      find(/\bcheckout\s*\(?\s*scm\b/g, (m, use) => skip(file.path, use.line, m[0], 'source checkout: the repository and commit come from the Jenkins job'));
      find(/\bgh\s+release\s+download\s/g, (m, use, rest) => {
        const [tag = null] = operands(rest, /^(-[pDORA]|--(pattern|dir|output|repo|archive))$/);
        const repo = /\s(?:-R|--repo)[ =]["']?([^\s"']+)/.exec(` ${rest}`)?.[1] ?? 'ethosengine/elohim'; // gh takes the checkout's own
        const pin = tag == null ? 'moving' : pinOf(tag, true);
        if (pin === 'unresolved') note(m, use, 'release tag built from a variable', 'GitHub releases');
        const files = [...rest.matchAll(/\s(?:-p|--pattern)[ =]["']?([^\s"']+)/g)].map(x => x[1]);
        for (const name of files.length ? files : ['every file']) take({ supplier: 'GitHub releases', kind: 'download', name: `${repo}:${name}`, version: tag, source: `https://github.com/${repo}`, pin }, use);
      });
      find(/\bnix-env\s/g, (m, use, rest) => eachWord(rest, w => {
        if (/^nix(pkgs|os)\./.test(w)) take({ supplier: 'Nix caches', kind: 'download', name: w, pin: 'moving' }, use);
        else skip(file.path, use.line, w, 'package name this program does not read');
      }));
      for (const [tool, verb, supplier] of [['apt(?:-get)?', 'install', 'Distribution packages (apt)'], ['apk', 'add', 'Distribution packages (apk)'], ['(?:micro)?(?:dnf|yum)', 'install', 'Distribution packages (rpm)']]) {
        find(call(tool, verb), (m, use, rest) => eachWord(rest, w => {
          const [, name, v = null] = /^([a-z0-9][\w.+:-]*)(?:=(.+))?$/i.exec(w) ?? [];
          if (!name) skip(file.path, use.line, w, 'package name this program does not read', supplier);
          else take({ supplier, kind: 'download', name, version: v, pin: v == null ? 'none' : OPEN.test(v) ? 'unresolved' : /\*/.test(v) ? 'moving' : 'version' }, use);
        }, /^(-[toc]|--(target-release|option|virtual|repository)|-X)$/));
      }
      find(call('pip3?', 'install'), (m, use, rest) => {
        if (/\s(-i|-f|--(extra-)?index-url|--find-links)\b/.test(m[0] + rest)) return note(m, use, 'package index named in the command is not read');
        if (/\s(-r|-e|-c|--requirement|--editable|--constraint)\b/.test(` ${rest}`)) note(m, use, 'requirements file or path is not read', 'PyPI');
        return eachWord(rest, w => {
          const [, name, how, v = null] = /^([\w.-]+)(?:\[[^\]]*\])?(?:(===?|[~!<>]=?)(.+))?$/.exec(w) ?? [];
          if (!name || /^\.+$/.test(name)) skip(file.path, use.line, w, 'package name this program does not read', 'PyPI');
          else take({ supplier: 'PyPI', kind: 'download', name, version: v && (how.startsWith('==') ? v : how + v), pin: !v ? 'none' : how.startsWith('==') ? pinOf(v) : 'moving' }, use);
        }, PIP_VALUED);
      });
      const npmPackages = (m, use, rest, { kind = 'npm', first = false } = {}) => {
        const asked = /--registry[ =]["']?([^\s"']+)/.exec(m[0] + rest)?.[1];
        if (asked && OPEN.test(asked)) return skip(file.path, use.line, rest, 'package registry built from a variable');
        for (const w of operands(rest, NPM_VALUED).slice(0, first ? 1 : undefined)) {
          const at = w.lastIndexOf('@'), name = at > 0 ? w.slice(0, at) : w, v = at > 0 ? w.slice(at + 1) : null;
          if (/^\.{0,2}\//.test(name)) continue; // a path is our own
          if (!/^(@[\w.-]+\/)?[\w.-]+$/.test(name)) { skip(file.path, use.line, w, 'package name this program does not read'); continue; }
          const registry = asked ?? npmScopes.get(name.split('/')[0]) ?? npmDefault ?? 'https://registry.npmjs.org/';
          take({ supplier: supplierOfUrl(registry), kind, name, version: v, source: asked ?? null, pin: v ? pinOf(v) : 'moving' }, use);
        }
        return undefined;
      };
      find(call('npm', 'install|i|ci'), (m, use, rest) => {
        if (/\s(-g|--global)\b/.test(m[0] + rest)) return npmPackages(m, use, rest);
        return skip(file.path, use.line, s.text.slice(m.index), 'npm install outside the pnpm lockfile: no tracked file says what it takes', 'npmjs');
      });
      find(call('npm', 'pack|view'), (m, use, rest) => npmPackages(m, use, rest, { first: true, kind: m[1] === 'view' ? 'lookup' : 'npm' }));
      find(call('pnpm', 'dlx|add'), (m, use, rest) => npmPackages(m, use, rest, { first: m[1] === 'dlx' }));
      find(call('pnpm', 'install|i'), (m, use, rest) => {
        if (!/--frozen-lockfile(?!=false)/.test(rest)) skip(file.path, use.line, s.text.slice(m.index), 'pnpm install without --frozen-lockfile: it may take versions the lockfile does not name', 'npmjs');
      });
      find(/\bnpx\s/g, () => counts.npx++);
      find(/\bcorepack\s+enable\b/g, (m, use) => {
        // The version is in the package.json of the directory it runs in, which this line does not name.
        skip(file.path, use.line, m[0], 'corepack enable: takes the packageManager of the package.json where it runs', 'Node and corepack');
        take({ supplier: 'Node and corepack', kind: 'download', name: 'the packageManager of the working directory', pin: 'unresolved' }, use);
      });
      find(/\bcorepack\s+(?:prepare|use|install)\s/g, (m, use, rest) => {
        const [name, v = null] = (words(rest).find(w => /^(pnpm|yarn|npm)@/.test(w)) ?? '').split('@');
        if (name) take({ supplier: 'Node and corepack', kind: 'download', name, version: v, pin: pinOf(v) }, use);
        else note(m, use, 'corepack without a package manager and version', 'Node and corepack');
      });
      find(/\b(?:yarn|bun|uv|pipx|gem|brew|conda|poetry|helm|snap|go|gh\s+run|nix-channel|nix-shell)\s+(?:tool\s+|global\s+)?(?:install|add|dlx|sync|pull|get|download|--update|-p)(?![\w-])/g, (m, use) => {
        if (!/^go\s+install/.test(m[0])) note(m, use, 'install command this program has no rule for');
      });
      find(call(String.raw`cargo(?:\s+\+\S+)?`, 'install|binstall'), (m, use, rest) => {
        const crates = operands(rest, CARGO_VALUED), v = /--(?:version|vers)[ =]["']?([^\s"']+)/.exec(rest)?.[1];
        if (/--path\b/.test(rest)) return;
        if (/--(git|registry|index)\b/.test(rest) || !crates.length) { note(m, use, 'cargo install source not read'); return; }
        for (const crate of crates) {
          const [name, inline] = crate.split('@'), version = v ?? inline ?? null;
          if (!/^[a-z][\w-]*$/i.test(name)) skip(file.path, use.line, crate, 'package name this program does not read', 'crates.io');
          else take({ supplier: 'crates.io', kind: 'crate', name, version, pin: version ? pinOf(version) : 'moving' }, use);
        }
      });
      find(/\brustup\s+(toolchain\s+install|component\s+add|target\s+add|default|install|update)\s/g, (m, use, rest) => {
        const part = /component|target/.exec(m[1])?.[0], named = operands(rest, /^(--(profile|component|target|toolchain)|-[ct])$/);
        // A component follows the toolchain it is added to, which this line does not name.
        const one = (w, what) => {
          if (OPEN.test(w)) skip(file.path, use.line, w, 'Rust component or toolchain built from a variable');
          else take({ supplier: 'static.rust-lang.org', kind: 'download', name: what ? `rust ${what} ${w}` : 'rust toolchain', version: what ? null : w, pin: what ? 'none' : pinOf(w) }, use);
        };
        for (const w of named) one(w, part);
        for (const [, key, list] of rest.matchAll(/\s(-c|-t|--component|--target)[ =]([^\s"']+)/g)) for (const w of list.split(',')) one(w, /c/.test(key) ? 'component' : 'target');
        if (!named.length) note(m, use, 'rustup without a name', 'static.rust-lang.org');
      });
      find(/\b(playwright|cypress)\s+install\b/g, (m, use, rest) => {
        const named = words(rest).filter(w => !w.startsWith('-'));
        for (const w of named.length ? named : ['default browsers']) take({ supplier: `Browser downloads (${m[1]})`, kind: 'download', name: w, pin: 'none' }, use);
      });
      find(/\bgo\s+install\s/g, (m, use, rest) => eachWord(rest, w => {
        const [name, v = null] = w.split('@');
        if (/\./.test(name) && !name.startsWith('.')) take({ supplier: supplierOfUrl(name), kind: 'git', name, version: v, pin: v ? pinOf(v) : 'moving' }, use);
      }));
      find(/\bnix\s+(?:develop|build|run|shell|profile\s+install)\s/g, (m, use, rest) => eachWord(rest, w => {
        if (/^github:/.test(w)) flakeRef(w, use);
        else if (/^nixpkgs#/.test(w)) take({ supplier: 'GitHub git', kind: 'flake', name: w, pin: 'moving' }, use);
        else if (/^(git|gitlab|sourcehut|tarball|https?)[+:]|^nixpkgs\//.test(w)) flakeRef(w, use);
      }));
      if (kind !== 'Dockerfile' && kind !== 'justfile') {
        const m = /^\s*(?:- )?image:\s*["']?([^\s"'#]+)/.exec(s.text);
        if (m) pulled(m[1], useAt(s, m.index, m[0].length));
      }
      // Publishing commands send an image out; a Dockerfile's own names are read by its FROM lines.
      if (kind !== 'Dockerfile') find(IMAGE_REF, (m, use) => {
        if (taken.has(m[0]) || /\b(push|tag|rmi|login|inspect)\s/.test(commandAt(s.text, m.index))) return;
        if (/@sha256:/.test(m[0]) || /--build-arg[ =]["']?\w+=["']?$/.test(s.text.slice(0, m.index))) pulled(m[0], use);
        else loose.push([m[0], use]);
      });
    }
    for (const [ref, use] of loose) if (!taken.has(ref)) skip(file.path, use.line, ref, 'image named outside a pull: the line does not say whether it is taken or published', parseImage(ref).supplier);
    if (kind === 'Jenkinsfile') copies(file, list, useAt);
  }

  /** copyArtifacts takes another job's archived files; its arguments run over several lines. */
  function copies(file, list, useAt) {
    list.forEach((s, i) => {
      const at = s.text.search(/\bcopyArtifacts\s*\(/);
      if (at < 0) return;
      const call = list.slice(i, i + 12).map(x => x.text).join('\n');
      let depth = 0, end = call.indexOf('(', at);
      for (; end < call.length; end++) { if (call[end] === '(') depth++; if (call[end] === ')' && --depth === 0) break; }
      const args = call.slice(at, end);
      const job = /projectName:\s*(?:"((?:\$\{[^}]*\}|[^"])*)"|'([^']*)'|([\w.]+))/.exec(args);
      const name = job?.[1] ?? job?.[2] ?? (job?.[3] ? `\${${job[3]}}` : null);
      const selector = /selector:\s*(\w+)/.exec(args)?.[1] ?? null;
      const use = { ...useAt(s, at, 0), fromVariable: undefined, required: /optional:\s*true/.test(args) ? 'optional' : UNKNOWN };
      const open = !name || OPEN.test(name);
      if (open || selector === 'specific') skip(file.path, use.line, `${name ?? 'copyArtifacts'} ${selector ?? ''}`, 'job name or build number built from a variable');
      take({ supplier: 'Jenkins artifacts', kind: 'artifact', name: name ?? UNKNOWN, version: selector, pin: /^last/.test(selector ?? '') || !selector ? 'moving' : 'unresolved' }, use);
    });
  }

  const CHECKS = /\|\s*(sha256sum|shasum)\b[^|;&\n]*\s(-\w*c|--check)\b/;
  const STOPS = /(?:^|[;{(&|\n]|\b(?:then|else|do)\s)\s*(?:(?:exit|return)\b(?!\s+0)|(?:die|fail|false|error|abort)\b)/;
  /**
   * Whether a failed check in `text` changes what happens. A failure that is caught (`||`) must stop, and
   * a check that is asked (`if`) must stop, or be what lets the file be used. A check on its own counts:
   * whether the script runs with set -e is not judged.
   */
  function decides(text) {
    const at = CHECKS.exec(text);
    if (!at) return false;
    const after = text.slice(at.index + at[0].length).replace(/"(?:[^"\\]|\\.)*"|'[^']*'/g, '""').replace(/\d?>&?\s*[^\s;|&]+/g, ' ');
    const caught = /^(?:[^|;&\n]|&&)*\|\|\s*(\{[^}]*|[^;&|\n]*)/.exec(after)?.[1];
    if (caught !== undefined) return STOPS.test(caught);
    const asked = /(?:^|[;&|{(\n]|\b(?:then|else|do)\s)\s*(?:if|elif|while|until)\s+(!\s)?[^;\n]*$/.exec(text.slice(0, at.index));
    if (!asked) return true;
    const branch = after.split(/\bfi\b/)[0];
    return STOPS.test(branch) || (!asked[1] && /\b(mv|cp|install|tar|unzip|return|exit)\b/.test(branch.split(/\belse\b/)[0]));
  }
  /**
   * The sha256 a download is checked against, or null. Either its command takes the hash with the one
   * address (`fetch <file> <hash> <url>`, a function here that runs sha256sum -c), or a later `sha256sum -c`
   * line pairs a hash with the name the download was saved under.
   */
  function checksum(file, list, at, index, own) {
    const url = /https?:\/\/[^\s"']+/g, hashes = own.replace(url, '').match(/\b[0-9a-f]{64}\b/g) ?? [];
    const tool = /\b(curl|wget)\s/.exec(own)?.[1];
    if (!tool) {
      const body = file.text.split(new RegExp(`^\\s*(?:function\\s+)?${/^\s*([\w-]+)/.exec(own)?.[1] ?? '\\d'}\\s*\\(\\)`, 'm'))[1]?.split(/^\}|\}$/m)[0].replace(/^\s*#.*$/gm, '') ?? '';
      const checks = /^\s*ADD\s+(--\S+\s+)*--checksum=/i.test(own) || decides(body);
      return checks && hashes.length === 1 && own.match(url).length === 1 ? `sha256:${hashes[0]}` : null;
    }
    // Several addresses or saved names in one command: which belongs to which is not worked out.
    if (own.match(url).length > 1 || (own.match(/\s(-[a-zA-Z]*[oO]|--output|--remote-name|--output-document)(?=[\s=]|$)/g) ?? []).length > 1) return null;
    const output = (tool === 'curl' ? /\s(?:(?:-[a-zA-Z]*o|--output)[\s=]+|>\s*)["']?([^\s"'&]+)/ : /\s(?:-[a-zA-Z]*O|--output-document)[\s=]*["']?([^\s"']+)/).exec(own)?.[1];
    const named = tool === 'wget' || /\s(-[a-zA-Z]*O|--remote-name)\b/.test(own); // else the bytes go to a pipe
    const saved = output ?? (named ? basename(own.match(url)[0].replace(/[?#].*/, '')) : null);
    if (!saved) return null;
    const same = other => other === saved || other.endsWith(`/${saved}`) || saved.endsWith(`/${other}`);
    for (let i = at; i < list.length; i++) {
      const text = i === at ? list[i].text.slice(index + 1) : list[i].text;
      for (const command of text.split(/&&|\|\||;/)) {
        const pair = /\b([0-9a-f]{64})["']?\s+["'*]*([^\s"'|)]+)/.exec(command);
        if (pair && same(pair[2]) && CHECKS.test(command)) {
          const before = text.slice(0, text.indexOf(command)).split(/[;\n]/).pop();
          return decides([before + text.slice(text.indexOf(command)), ...list.slice(i + 1).map(s => s.text)].join('\n')) ? `sha256:${pair[1]}` : null;
        }
        if (/\b(curl|wget)\s/.test(command) && words(command).some(same)) return null; // the name is written again
      }
    }
    return null;
  }

  /** For an address put in a variable: the one sha256 that every download through it is checked against. */
  function checksumOfUses(file, list, address) {
    const found = new Set();
    list.forEach((s, i) => {
      const at = s.original.includes(address) ? -1 : s.text.indexOf(address);
      if (at < 0) return;
      const own = commandAt(s.text, at), digest = checksum(file, list, i, at, own);
      if (digest || /\b(curl|wget)\s/.test(own)) found.add(digest);
    });
    return found.size === 1 ? [...found][0] : null;
  }

  for (const kind of ['Jenkinsfile', 'shell script', 'justfile', 'devfile', 'YAML with images', 'GitHub workflow']) each(kind, file => commands(file, kind));
  each('GitHub workflow', file => file.lines.forEach((text, i) => {
    const m = /^\s*(?:- )?uses:\s*([^@\s]+)@(\S+)/.exec(text);
    if (m && !m[1].startsWith('.')) take({ supplier: 'GitHub git', kind: 'git', name: `github.com/${m[1]}`, version: m[2], digest: isCommit(m[2]) ? `git-commit:${m[2]}` : null, pin: isCommit(m[2]) ? 'digest' : 'moving' }, { path: file.path, line: i + 1 });
  }));
  each('Dockerfile', file => {
    const local = new Set(), list = statements(file.lines, 'Dockerfile', counts, gitlinks);
    const syntax = /^#\s*syntax\s*=\s*(\S+)/.exec(file.lines[0]);
    if (syntax) image(syntax[1], { path: file.path, line: 1, scope: 'build' });
    for (const s of list) {
      const from = /^\s*FROM\s+(?:--platform=\S+\s+)?(\S+)(?:\s+AS\s+(\S+))?/i.exec(s.text);
      const copied = [/^\s*(?:COPY|ADD)\s.*?--from=(\S+)/i.exec(s.text), ...s.text.matchAll(/--mount=\S*?\bfrom=([^,\s]+)/g)];
      // A name given by an earlier AS, or a stage number, is this file's own.
      for (const [, ref] of [from, ...copied].filter(Boolean)) if (!local.has(ref.toLowerCase()) && !/^\d+$/.test(ref)) image(ref, { path: file.path, line: s.starts[0][1], scope: 'build', fromVariable: !s.original.includes(ref) });
      if (from?.[2]) local.add(from[2].toLowerCase());
    }
    commands(file, 'Dockerfile');
  });

  each('package.json', file => {
    const manifest = json(file);
    if (!manifest) return;
    const lineOf = key => file.lines.findIndex(t => t.includes(`"${key}":`)) + 1 || 1;
    if (manifest.packageManager) {
      const [, name, v, hash] = /^([^@]+)@([^+]+)(?:\+(.+))?$/.exec(manifest.packageManager) ?? [];
      if (name) take({ supplier: 'Node and corepack', kind: 'download', name, version: v, digest: hash?.replace('.', ':') ?? null, pin: hash ? 'digest' : pinOf(v) }, { path: file.path, line: lineOf('packageManager') });
      else skip(file.path, lineOf('packageManager'), manifest.packageManager, 'packageManager this program does not read');
    }
    const list = Object.entries(manifest.scripts ?? {}).filter(([, text]) => typeof text === 'string').map(([key, text]) => ({ text: `${text} `, original: `${text} `, starts: [[0, lineOf(key)]] }));
    commands(file, 'package.json', list);
    const wants = ['dependencies', 'devDependencies', 'optionalDependencies'].some(k => Object.keys(manifest[k] ?? {}).length);
    if (wants && !importers.has(dirname(file.path))) skip(file.path, null, manifest.name ?? 'package.json', 'has dependencies but no tracked lockfile covers it');
  });

  const namedFrom = jenkinsfilesNaming(files);
  for (const row of rows.values()) {
    const at = row.files.map(f => f.path);
    row.selectedBy = [...new Set(steps.filter(s => at.some(s.match)).map(s => s.step))].sort();
    row.namedFrom = [...new Set(at.flatMap(path => [...namedFrom.get(path) ?? []]))].sort();
  }
  const order = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
  return {
    rows: [...rows.values()].sort((a, b) => order(a.supplier, b.supplier) || order(a.kind, b.kind) || order(a.name, b.name) || order(a.version ?? '', b.version ?? '')),
    registries, notRead, filesRead, excluded, counts,
  };
}

// Written without a directory, these mean whichever one lies where the command runs.
const WORKING_DIRECTORY = /^(\.\/)?(package\.json|pnpm-lock\.yaml|Cargo\.(toml|lock)|flake\.(nix|lock)|\.npmrc|\.nvmrc)$/;

/** For each file, the Jenkinsfiles that name it, followed through shell and Groovy files only. */
function jenkinsfilesNaming(files) {
  const byName = Map.groupBy(files, f => basename(f.path)), byPath = new Map(files.map(f => [f.path, f]));
  // A path is written from the root, beside the caller, or after a variable; else it must be the only one.
  const find = (token, from) => {
    if (WORKING_DIRECTORY.test(token)) return null;
    const path = token.split('/').filter(part => !/^\.{0,2}$/.test(part)).join('/');
    if (path.includes('/') && byPath.has(path)) return path;
    const beside = join(dirname(from), path);
    if (byPath.has(beside)) return beside;
    const same = (byName.get(basename(path)) ?? []).filter(f => f.path.endsWith(`/${path}`));
    return same.length === 1 ? same[0].path : null;
  };
  const targets = file => {
    const out = new Set();
    for (const line of file.lines) {
      if (COMMENT(file.kind).test(line)) continue;
      const tokens = line.replace(/\$\{[^}]*\}|\$\w+/g, '').match(/[\w.@\/-]*[\w-]\/?/g) ?? [];
      for (const token of tokens) if (/[./]/.test(token)) out.add(find(token, file.path));
      if (!/\bnix\s+develop\b/.test(line)) continue;
      // A flake is entered by its directory, or by none at all: then the caller's own is assumed.
      const dirs = tokens.map(t => t.replace(/^\//, '')).filter(t => byPath.has(join(t, 'flake.nix')));
      for (const dir of dirs.length ? dirs : [dirname(file.path)]) for (const name of ['flake.nix', 'flake.lock']) out.add(join(dir, name));
    }
    return out;
  };
  const known = new Map(), named = new Map();
  for (const start of files.filter(f => f.kind === 'Jenkinsfile' && !f.path.endsWith('.groovy'))) {
    const seen = new Set([start.path]);
    for (const path of seen) { // grows while it is walked
      const file = byPath.get(path);
      if (!named.has(path)) named.set(path, new Set());
      named.get(path).add(start.path);
      if (!/^(Jenkinsfile|shell script)$/.test(file?.kind)) continue;
      if (!known.has(path)) known.set(path, targets(file));
      for (const next of known.get(path)) if (byPath.has(next) && !/(^|[/.])Jenkinsfile$/.test(next)) seen.add(next);
    }
  }
  return named;
}

/** Jenkins stages as line ranges: a stage ends at the first closing brace no deeper than its own line. */
export function stagesOf(lines) {
  const stages = [];
  lines.forEach((text, i) => {
    const m = /^(\s*)stage\s*\(\s*["']([^"']+)["']\s*\)/.exec(text);
    if (!m) return;
    const end = lines.findIndex((t, j) => j > i && /^\s*\}/.test(t) && /^\s*/.exec(t)[0].length <= m[1].length);
    if (end > 0) stages.push({ name: m[2], from: i + 1, to: end + 1 });
  });
  return stages;
}

/** Only what the file's kind or the stage's own name says. */
function scopeOf(kind, stage) {
  if (kind === 'devfile') return 'developer';
  if (kind === 'Dockerfile') return 'build';
  if (!stage) return UNKNOWN;
  if (/deploy/i.test(stage)) return 'deploy';
  if (/test|quality gate|validat|e2e|lint/i.test(stage)) return 'test';
  if (/build|install|package/i.test(stage)) return 'build';
  return UNKNOWN;
}

// ── printing ─────────────────────────────────────────────────────────────────

const LIST_UP_TO = 60; // longer lists are for --json
const LOOKED_PAST = [
  'downloads made by Node, Python or Rust programs, and by the build scripts of crates and packages',
  'addresses in TypeScript that the reader\'s browser loads (unpkg.com)',
  'what a base image already holds, and what a flake\'s own code takes from nixpkgs or an overlay',
  'images given to a program as its own option, held in a variable without a registry name, or filled in by a deploy (their manifests are under not read)',
  'which source is tried first and which is a fallback: read the script',
  'images in YAML written in one line, as repository and tag, or as newName; YAML with no image line; images in JSON named by tag only; registry images without a tag outside a pull',
  'flake inputs written as attribute sets, what git takes from a remote by its name, and tracked links to something untracked unless the name says what it is',
  'addresses of our own running hosts, cluster-local names and IP addresses',
];

function print(map) {
  const out = [];
  const tally = (list, key) => {
    const n = {};
    for (const item of list) n[item[key]] = (n[item[key]] ?? 0) + 1;
    return Object.entries(n).sort((a, b) => b[1] - a[1]).map(([k, v]) => `${k} ${v}`).join(', ');
  };
  const suppliers = Map.groupBy(map.rows, r => r.supplier);
  for (const { supplier } of [...map.registries, ...map.notRead.filter(n => n.supplier)]) if (!suppliers.has(supplier)) suppliers.set(supplier, []);
  const sorted = [...suppliers].sort((a, b) => b[1].length - a[1].length || (a[0] < b[0] ? -1 : 1));
  out.push(`What the builds take from outside: ${map.rows.length} rows from ${sorted.length} suppliers.`, 'This says what files ask for. It does not say that anything is available or recoverable.', '"<-" lists the Jenkinsfiles that name the file, directly or through scripts; none shown means none found, not unused.', '');
  for (const [supplier, rows] of sorted) {
    out.push(`${supplier}: ${rows.length}`);
    if (rows.length) out.push(`  kind: ${tally(rows, 'kind')} | pin: ${tally(rows, 'pin')} | first-party: ${rows.filter(r => r.firstParty).length}`);
    const open = map.notRead.filter(n => n.supplier === supplier).length;
    if (open) out.push(`  under not read: ${open}`);
    for (const r of map.registries.filter(x => x.supplier === supplier)) out.push(`  registry ${r.name}: ${r.url} (${r.file}:${r.line})`);
    if (rows.length > LIST_UP_TO) out.push('  the rows are in --json');
    else for (const r of rows) {
      const [first, ...more] = r.files;
      out.push(`  - ${r.kind === 'lookup' ? 'asks for ' : ''}${r.name}${r.version ? ` ${r.version}` : ''} [${r.pin}]${r.firstParty ? ' first-party' : ''}${r.files.every(f => f.fromVariable) ? ' (filled in from a variable in the file)' : ''} ${first.path}:${first.lines.join(',')}${more.length ? ` and ${more.length} more` : ''}${r.namedFrom.length ? ` <- ${r.namedFrom.join(', ')}` : ''}`);
    }
    out.push('');
  }
  out.push(`Not read: ${map.notRead.length}`);
  for (const [reason, list] of Map.groupBy(map.notRead, n => n.reason)) {
    out.push(`  ${reason}: ${list.length}`);
    for (const n of list) out.push(`    ${n.file}${n.line ? `:${n.line}` : ''}  ${n.what.replace(/\s+/g, ' ').slice(0, 120)}`);
  }
  const { counts } = map;
  out.push('', `Files read: ${Object.entries(map.filesRead).map(([k, v]) => `${k} ${v}`).join(', ')}`);
  out.push(`Left out as test inputs or documents (fixtures, __fixtures__, testdata and __tests__ directories, *.test.* and *-test.groovy files, genesis/docs): ${map.excluded.length}`);
  out.push(`Not counted as rows: ${counts.inTreeCrates} in-tree crate entries, ${counts.inTreeNpm} in-tree npm entries, ${counts.npx} npx calls (npx downloads only what is not installed), ${counts.printed} lines or commands a script only prints.`);
  out.push('Not looked at:', ...LOOKED_PAST.map(x => `  ${x}`));
  return `${out.join('\n')}\n`;
}

function main(argv) {
  let root = resolve(dirname(fileURLToPath(import.meta.url)), '../..'), json = false;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--json') json = true;
    else if (argv[i] === '--root' && argv[i + 1]) root = resolve(argv[++i]);
    else { process.stderr.write('usage: registry-map.mjs [--json] [--root <dir>]\n'); process.exitCode = 2; return; }
  }
  process.stdout.on('error', error => { if (error.code !== 'EPIPE') throw error; }); // `| head` is a normal reader
  const map = readMap(root);
  process.stdout.write(json ? `${JSON.stringify({ ...map, notLookedAt: LOOKED_PAST }, null, 1)}\n` : print(map));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv.slice(2));
