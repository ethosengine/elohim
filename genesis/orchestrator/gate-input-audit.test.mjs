import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, statSync } from 'fs';
import { basename, dirname, matchesGlob, resolve } from 'path';
import { fileURLToPath } from 'url';
import picomatch from 'picomatch';
import { SUITE_READ_LISTS, UNAUDITED_RECIPE_PROJECTS, auditProject, DEVICE_EPR_MARKER, deviceEprReaders, declarationScopes, declarationsIn, exhaustInputs, globCovers, isReadPattern, readCovers, readSet, repositoryFiles, suiteReadSet } from './gate-input-audit.mjs';
import { GATE_EXHAUST } from './gate-evidence.mjs';
import { broadGovernancePattern, isGovernancePath, oracleFilesFor } from './gate-inputs.mjs';
import { NAMED_READ_SET_PROJECTS } from './gate-preflight.mjs';
import { loadManifests } from './manifest-utils.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';

const root = '/fixture';
const file = 'crates/example/tests/reads.rs';
const project = { dir: 'crates/example' };

function fixture(text, sources = ['crates/example/**'], extra = {}) {
  const files = { 'crates/example/Cargo.toml': '[package]', [file]: text, ...extra };
  return {
    root, project, sources,
    listFiles: () => Object.keys(files),
    readFile: path => {
      const rel = path.slice(root.length + 1);
      if (Object.hasOwn(files, rel)) return files[rel];
      throw Object.assign(new Error(`missing ${path}`), { code: 'ENOENT' });
    },
  };
}

function audit(...args) {
  return auditProject(fixture(...args)).undeclared;
}

test('manifest concat includes normalize parent segments from the nearest crate', () => {
  assert.deepEqual(audit('include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/data.json"));'), [
    { file, line: 1, path: 'shared/data.json', how: 'include_str' },
  ]);
});

test('concat with a variable resolves the directory of its literal prefix', () => {
  for (const expression of [
    'concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/", $path)',
    'concat!(env!("CARGO_MANIFEST_DIR"), "/../", "../shared/schema-", $path, ".json")',
    'concat!("../../../shared/", $path)',
  ]) {
    assert.deepEqual(readSet(fixture(`include_str!(${expression});`)), { paths: ['shared'], unresolved: [] });
    assert.deepEqual(audit(`include_str!(${expression});`), [{ file, line: 1, path: 'shared', how: 'include_str' }]);
  }
});

test('readSet includes declared and undeclared files and directory reads, sorted and deduplicated', () => {
  assert.deepEqual(readSet(fixture(`include_str!("../../../shared/undeclared.json");
include_bytes!("../../../shared/declared.json");
include_str!("../../../shared/undeclared.json");
include_str!("../fixtures/local.json");
std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/dir"));
Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/constructed-dir");`,
  ['crates/example/**', 'shared/declared.json'])), {
    paths: ['crates/example/fixtures/local.json', 'shared/constructed-dir', 'shared/declared.json', 'shared/dir', 'shared/undeclared.json'],
    unresolved: [],
  });
});

test('readSet preserves unresolved source locations and expressions', () => {
  assert.deepEqual(readSet(fixture('\ninclude_bytes!(unknown!());')), {
    paths: [], unresolved: [{ file, line: 2, expr: 'include_bytes!(unknown!())' }],
  });
});

test('concat directory prefixes resolve manifest paths but transformations and repository roots stay unresolved', () => {
  const prefix = 'Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/", $path))';
  assert.deepEqual(readSet(fixture(`std::fs::read_dir(${prefix});`)), { paths: ['shared'], unresolved: [] });
  for (const expression of [`${prefix}.parent()`, `${prefix}.join("../other")`,
    'include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $path))']) {
    const result = readSet(fixture(`${expression};`));
    assert.deepEqual(result.paths, []);
    assert.equal(result.unresolved.length, 1);
  }
});

test('a declared input passes', () => {
  assert.deepEqual(audit('include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/data.json"));',
    ['crates/example/**', 'shared/data.json']), []);
});

test('an undeclared include reports its source file and line', () => {
  assert.deepEqual(audit('// comment\n\nconst DATA: &[u8] = include_bytes!("../../../shared/data.bin");'), [
    { file, line: 3, path: 'shared/data.bin', how: 'include_bytes' },
  ]);
});

test('a terminal ** covers nested paths and the directory, with a component boundary', () => {
  assert.equal(globCovers('a/b/**', 'a/b/c/d.json'), true);
  assert.equal(globCovers('a/b/**', 'a/b'), true);
  assert.equal(globCovers('a/b/**', 'a/b-sibling/c.json'), false);
});

test('an exact glob does not cover a sibling or a descendant', () => {
  assert.equal(globCovers('a/b.json', 'a/c.json'), false);
  assert.equal(globCovers('a/b.json', 'a/b.json/child'), false);
  assert.equal(globCovers('a/b.json', 'a/b.json'), true);
  assert.equal(globCovers('**/build-manifest.json', 'a/build-manifest.json'), false);
});

test('a join chain with a trailing variable resolves to its literal directory', () => {
  for (const constructor of ['Path::new', 'std::path::PathBuf::from']) {
    const text = `${constructor}(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name);`;
    assert.deepEqual(readSet(fixture(text)), { paths: ['crates/example/fixtures'], unresolved: [] });
  }
  assert.deepEqual(audit('Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared").join(name);',
    ['crates/example/**', 'shared/**']), []);
});

test('parent and normalized literal joins precede a variable filename', () => {
  assert.deepEqual(readSet(fixture(`PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    .parent().unwrap().join("../shared/unused/..").join(name);`)), {
    paths: ['shared'], unresolved: [],
  });
});

test('transformations after a variable join remain unresolved', () => {
  for (const suffix of ['.parent().unwrap()', '.join("../elsewhere")', '.replace_extension(ext)']) {
    const result = readSet(fixture(`PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)${suffix};`));
    assert.deepEqual(result.paths, []);
    assert.equal(result.unresolved.length, 1);
  }
});

test('a one-level local helper resolves its callers without keeping its root constructor', () => {
  assert.deepEqual(readSet(fixture(`fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
  }
  fn read() {
    std::fs::read(repo().join("shared/data.json"));
    repo().join("shared/fixtures").join(name);
  }`)), { paths: ['shared/data.json', 'shared/fixtures'], unresolved: [] });
});

test('E9: a helper that binds its manifest chain once and joins the binding resolves like the chain', () => {
  // doorway/doorway-service/tests/schema_contract.rs: schema_dir() wrote its root this way, and the
  // audit saw only the crate directory, so its real schema read was keyed by another crate's test.
  assert.deepEqual(readSet(fixture(`fn schema_dir() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.join("../../shared/schemas")
  }
  fn load() {
    std::fs::read_dir(schema_dir().join("views"));
  }`)), { paths: ['shared/schemas/views'], unresolved: [] });
  for (const body of [
    'let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")); dir.join("../../shared/schemas")',
    'let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")); touch(); dir.join("../../shared/schemas")',
    'let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")); other.join("../../shared/schemas")',
  ]) {
    const result = readSet(fixture(`fn schema_dir() -> PathBuf { ${body} }\nstd::fs::read_dir(schema_dir().join("views"));`));
    assert.ok(!result.paths.includes('shared/schemas/views'), body);
  }
});

test('helpers with statements, arguments or ambiguous names are not inferred', () => {
  for (const definition of [
    'fn repo() -> PathBuf { touch(); PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..") }',
    'fn repo(name: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(name) }',
    `mod a { fn repo() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..") } }
     mod b { fn repo() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..") } }`,
  ]) {
    const result = readSet(fixture(`${definition}\nrepo().join("shared/data.json");`));
    assert.ok(result.unresolved.length > 0);
    assert.ok(!result.paths.includes('shared/data.json'));
  }
});

test('helper expansion stops at one level', () => {
  const result = readSet(fixture(`fn base() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../shared")
  }
  fn indirect() -> PathBuf { base().join("fixtures") }
  std::fs::read(indirect().join("data.json"));`));
  assert.deepEqual(result, { paths: ['shared/fixtures'], unresolved: [] });
});

test('methods, qualified names and shadowed callables do not borrow a local helper body', () => {
  for (const invocation of ['other.repo()', 'other::repo()', 'repo()']) {
    const result = readSet(fixture(`fn repo() -> PathBuf {
      PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }
    fn use_other() {
      let repo = temporary_root;
      ${invocation}.join("shared/data.json");
    }`));
    assert.deepEqual(result.paths, []);
    assert.equal(result.unresolved.length, 1);
  }
});

test('a gate-reads comment within 15 lines resolves an otherwise unresolved walk', () => {
  for (const distance of [1, 15, 16]) {
    const result = readSet(fixture(`// gate-reads: shared/fixtures\n${'\n'.repeat(distance - 1)}Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(find_root);`));
    assert.deepEqual(result.paths, distance <= 15 ? ['shared/fixtures'] : []);
    assert.equal(result.unresolved.length, distance <= 15 ? 0 : 1);
  }
});

test('stacked gate-reads comments resolve the walk of the statement they sit above', () => {
  const result = readSet(fixture(`fn walk() {
    // gate-reads: shared/a.json
    // gate-reads: shared/b.json
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(find_root);
  }`));
  assert.deepEqual(result, { paths: ['shared/a.json', 'shared/b.json'], unresolved: [] });
});

test('a declaration away from its statement resolves nothing, before or after it', () => {
  for (const body of [
    `// gate-reads: shared/a.json\n    let unrelated = 1;\n    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(find_root);`,
    `Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(find_root);\n    // gate-reads: shared/a.json`,
  ]) {
    const result = readSet(fixture(`fn walk() {\n    ${body}\n  }`));
    assert.deepEqual(result.paths, []);
    assert.equal(result.unresolved.length, 1);
  }
});

test('a fixed-read declaration cannot mask a data-derived walk in the same function (row 76)', () => {
  const result = readSet(fixture(`fn fixture() {
    // gate-reads: shared/fixed.json
    let fixed = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let copy = fs::read(fixed.join("shared/fixed.json"));
    for entry in Path::new(env!("CARGO_MANIFEST_DIR")).ancestors() { visit(entry); }
  }`));
  assert.deepEqual(result.paths, ['shared/fixed.json']);
  assert.equal(result.unresolved.length, 1);
  assert.equal(result.unresolved[0].line, 5);
});

test('observing an annotated copy source preserves the audit and reports only its concrete path and scope', () => {
  const inputs = fixture(`fn copy(root: &Path) {
    // gate-reads(owner): shared
    let registry = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/measures.yaml");
    std::fs::copy(registry, destination(root)).unwrap();
  }`);
  for (const name of ['owner', 'other']) {
    const options = { ...inputs, project: { ...inputs.project, name } };
    const expected = { paths: ['shared/measures.yaml'], unresolved: [] };
    assert.deepEqual(readSet(options), expected);
    const observations = [];
    assert.deepEqual(readSet({ ...options, variant: {
      onDeclaration: ({ project, path }) => observations.push([project, path]),
    } }), expected);
    assert.deepEqual(observations, name === 'owner' ? [['owner', 'shared/measures.yaml']] : []);
  }
});

test('a declaration covers the reads derived from its construction through bindings', () => {
  const result = readSet(fixture(`fn copy() {
    // gate-reads: shared/data.json
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let name = pick();
    let bytes = fs::read(repo.join(name));
  }`));
  assert.deepEqual(result, { paths: ['shared/data.json'], unresolved: [] });
});

test('a **/<basename> declaration names one file kind across the repository, and no other wildcard is valid', () => {
  const walk = decl => readSet(fixture(`fn walk() {
    // gate-reads: ${decl}
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(find_root);
  }`));
  assert.deepEqual(walk('**/.epr-meta'), { paths: ['**/.epr-meta'], unresolved: [] });
  for (const invalid of ['shared/*.json', '**/a/b', '**/*', '*', 'shared/**']) {
    const result = walk(invalid);
    assert.deepEqual(result.paths, [], invalid);
    assert.equal(result.unresolved.length, 1, invalid);
  }
});

// Backlog steward-device-arrival-open-items row 7: the eprfs live-corpus legs keyed the workspace
// gate on the whole documentation tree. A scoped declaration gives a read to one gate project.
test('a gate-reads(<project>) declaration names its read for that project alone', () => {
  const text = `fn repo_root() -> PathBuf {
    // gate-reads(live-corpus): genesis/docs
    // gate-reads(live-corpus): **/CLAUDE.md
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p
  }`;
  const as = name => readSet({ ...fixture(text), project: { ...project, name } });
  assert.deepEqual(as('live-corpus'), { paths: ['**/CLAUDE.md', 'genesis/docs'], unresolved: [] });
  assert.deepEqual(as('workspace'), { paths: [], unresolved: [] },
    'another project neither keys on the read nor reports the claimed walk unresolved');
  assert.deepEqual(readSet(fixture(text)), { paths: ['**/CLAUDE.md', 'genesis/docs'], unresolved: [] },
    'a scan that names no project (reverse-dependency narrowing) sees every declared read');
  assert.deepEqual(auditProject({ ...fixture(text), project: { ...project, name: 'workspace' } }).undeclared, []);
});

test('an unscoped declaration beside a scoped one still keys every project, and a scope covers only its statement', () => {
  const mixed = `fn walk() {
    // gate-reads(live-corpus): genesis/docs
    // gate-reads: shared/fixtures
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(find_root);
  }`;
  const as = (text, name) => readSet({ ...fixture(text), project: { ...project, name } });
  assert.deepEqual(as(mixed, 'workspace'), { paths: ['shared/fixtures'], unresolved: [] });
  assert.deepEqual(as(mixed, 'live-corpus').paths, ['genesis/docs', 'shared/fixtures']);
  const beside = `fn walk() {
    // gate-reads(live-corpus): genesis/docs
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(find_root);
    let other = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(find_other);
  }`;
  const result = as(beside, 'workspace');
  assert.deepEqual(result.paths, []);
  assert.equal(result.unresolved.length, 1, 'the next statement is not claimed by the scoped line above its neighbour');
  for (const malformed of ['gate-reads(): genesis/docs', 'gate-reads(a b): genesis/docs', 'gate-reads (x): genesis/docs']) {
    const r = as(`fn walk() {\n    // ${malformed}\n    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(find_root);\n  }`, 'workspace');
    assert.deepEqual(r.paths, [], malformed);
    assert.equal(r.unresolved.length, 1, `${malformed} is not a declaration`);
  }
  assert.deepEqual(declarationScopes(mixed), [{ project: 'live-corpus', path: 'genesis/docs', line: 2 }]);
});

test('readCovers matches a basename read at the root and any depth only; source globs stay literal', () => {
  assert.ok(readCovers('**/.epr-meta', '.epr-meta'));
  assert.ok(readCovers('**/.epr-meta', 'a/b/.epr-meta'));
  assert.ok(!readCovers('**/.epr-meta', 'a/x.epr-meta'));
  assert.ok(!readCovers('**/.epr-meta', '.epr-meta/elohim/policy.json'));
  assert.ok(!globCovers('**/.epr-meta', 'a/b/.epr-meta'), 'manifest source globs do not gain basename patterns');
  assert.ok(readCovers('.', 'any/file'));
  assert.ok(readCovers('shared', 'shared/x') && !readCovers('shared', 'shared-other/x'));
  assert.ok(isReadPattern('**/.epr-meta') && !isReadPattern('**/a/b') && !isReadPattern('shared/**'));
});

test('gate-reads dot explicitly names the whole repository', () => {
  assert.deepEqual(readSet(fixture(`fn walk() {
    // gate-reads: .
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
  }`)), { paths: ['.'], unresolved: [] });
});

test('declarations in strings, block comments and other functions do not resolve a walk', () => {
  for (const decoy of [
    'const TEXT: &str = r#"\n// gate-reads: shared\n"#;',
    '/*\n// gate-reads: shared\n*/',
    'fn unrelated() {\n// gate-reads: shared\n}',
  ]) {
    const result = readSet(fixture(`${decoy}\nfn walk() { Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."); }`));
    assert.deepEqual(result.paths, []);
    assert.equal(result.unresolved.length, 1);
  }
});

test('declarations cannot name paths outside the repository or hide resolved reads', () => {
  for (const path of ['/outside', '../outside']) {
    const result = readSet(fixture(`// gate-reads: ${path}\ninclude_bytes!(unknown!());`));
    assert.deepEqual(result.paths, []);
    assert.equal(result.unresolved.length, 1);
  }
  assert.deepEqual(readSet(fixture(`// gate-reads: shared/decoy
    include_str!("../../../shared/actual.json");`)), {
    paths: ['shared/actual.json'], unresolved: [],
  });
});

test('literal join chains, parents and local string constants resolve', () => {
  const rows = audit(`const NAME: &str = "data.json";
Path::new(env!("CARGO_MANIFEST_DIR"))
  .parent().unwrap().parent().expect("root").join("shared").join(NAME);`);
  assert.deepEqual(rows, [{ file, line: 2, path: 'shared/data.json', how: 'CARGO_MANIFEST_DIR' }]);
});

test('direct fs reads and File::open accept manifest-built paths', () => {
  for (const read of ['std::fs::read', 'std::fs::read_to_string', 'read_dir', 'std::fs::File::open']) {
    const rows = audit(`${read}(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/data"));`);
    assert.deepEqual(rows, [{ file, line: 1, path: 'shared/data', how: 'CARGO_MANIFEST_DIR' }]);
  }
});

test('a local base followed by a literal read declares the concrete file', () => {
  const rows = audit(`fn test() {
let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared");
let path = base.join("data.json");
std::fs::read_to_string(&path).unwrap();
}`);
  assert.deepEqual(rows, [{ file, line: 4, path: 'shared/data.json', how: 'CARGO_MANIFEST_DIR' }]);
});

test('project tree covers includes even when sources name only the Rust file', () => {
  assert.deepEqual(audit('include_str!("../fixtures/data.json");', [file]), []);
});

test('the nearest Cargo.toml wins inside a nested workspace', () => {
  const nested = 'crates/example/member/src/lib.rs';
  const rows = audit('', ['crates/example/**'], {
    'crates/example/member/Cargo.toml': '[package]',
    [nested]: 'include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../shared/data.json"));',
  });
  assert.deepEqual(rows, [{ file: nested, line: 1, path: 'shared/data.json', how: 'include_str' }]);
});

test('fix 1 excludes dependency test roots but keeps #[path]-included tests support', () => {
  const files = {
    'apps/gate/Cargo.toml': '[package]',
    'apps/gate/tests/own.rs': 'include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/own.json"));',
    'crates/dependency/Cargo.toml': '[package]',
    'crates/dependency/src/lib.rs': '#[path = "../tests/support.rs"]\nmod support;',
    'crates/dependency/tests/dependency.rs': 'include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/dependency.json"));',
    'crates/dependency/tests/support.rs': 'include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/support.json"));',
  };
  const options = {
    root,
    project: { name: 'gate', dir: 'apps/gate' },
    sources: ['apps/gate/**', 'crates/dependency/**'],
    listFiles: () => Object.keys(files),
    readFile: path => {
      const rel = path.slice(root.length + 1);
      if (Object.hasOwn(files, rel)) return files[rel];
      throw Object.assign(new Error(`missing ${path}`), { code: 'ENOENT' });
    },
  };
  assert.deepEqual(readSet(options).paths, ['shared/dependency.json', 'shared/own.json', 'shared/support.json']);
  assert.deepEqual(readSet({ ...options, variant: { excludeDependencyTests: true } }), {
    paths: ['shared/own.json', 'shared/support.json'], unresolved: [],
  });
});

test('fix 2 resolves a manifest_store-style format join to its literal directory', () => {
  const manifestStore = 'elohim/eprfs/device-runtime/tests/manifest_store.rs';
  const files = {
    'elohim/eprfs/device-runtime/Cargo.toml': '[package]',
    [manifestStore]: 'std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../sdk/schemas/v1/views/{name}.schema.json")));',
    'elohim/sdk/schemas/v1/views/example.schema.json': '{}',
  };
  const options = {
    root, project: { name: 'gate', dir: 'elsewhere' }, sources: ['elohim/eprfs/**'],
    listFiles: () => Object.keys(files),
    readFile: path => {
      const rel = path.slice(root.length + 1);
      if (Object.hasOwn(files, rel)) return files[rel];
      throw Object.assign(new Error(`missing ${path}`), { code: 'ENOENT' });
    },
  };
  assert.deepEqual(readSet(options), { paths: ['elohim/eprfs/device-runtime'], unresolved: [] });
  assert.deepEqual(readSet({ ...options, variant: { resolveFormatJoin: true } }), {
    paths: ['elohim/sdk/schemas/v1/views'], unresolved: [],
  });
  delete files['elohim/sdk/schemas/v1/views/example.schema.json'];
  assert.deepEqual(readSet({ ...options, variant: { resolveFormatJoin: true } }), {
    paths: ['elohim/eprfs/device-runtime'], unresolved: [],
  });
  for (const unchanged of [
    'Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{name}.json"));',
    'Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../../../outside/{name}.json"));',
    'Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../sdk/schemas/{name}/../../outside.json"));',
  ]) {
    files[manifestStore] = unchanged;
    assert.deepEqual(
      readSet({ ...options, variant: { resolveFormatJoin: true } }),
      readSet(options),
    );
  }
});

test('comments and embedded source strings are not scanned as code', () => {
  assert.deepEqual(audit(`// include_str!("../../../missing")
/* nested /* include_bytes!("missing") */ comment */
let example = r###"include_str!("../../../missing")"###;
let path = "Path::new(env!(\\"CARGO_MANIFEST_DIR\\")).join(\\"missing\\")";
include_str!(r#"../fixtures/real.json"#);`), []);
});

test('whole-repository roots and ancestor searches stay unresolved', () => {
  for (const expr of ['.join("../..")', '.ancestors().nth(2)', '.ancestors().find_map(find_root)']) {
    const rows = audit(`Path::new(env!("CARGO_MANIFEST_DIR"))${expr};`);
    assert.equal(rows.length, 1);
    assert.equal(rows[0].how, 'unresolved');
  }
});

test('dynamic include expressions are reported', () => {
  const rows = audit('include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), unknown!()));');
  assert.equal(rows.length, 1);
  assert.equal(rows[0].how, 'unresolved');
});

test('unresolved concatenation and mutable ancestor searches are never dropped', () => {
  for (const expression of [
    'Path::new(concat!(env!("CARGO_MANIFEST_DIR"), unknown!()))',
    'Path::new(env!("CARGO_MANIFEST_DIR"))',
  ]) {
    const rows = audit(`let mut path = ${expression}; path.pop();`);
    assert.equal(rows.length, 1);
    assert.equal(rows[0].how, 'unresolved');
  }
});

test('reading a directory and a descendant still requires declaring the directory', () => {
  const rows = audit(`let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared");
std::fs::read_dir(&base);
std::fs::read(base.join("data.json"));`, ['crates/example/**', 'shared/data.json']);
  assert.ok(rows.some(row => row.path === 'shared' && row.line === 2));
});

test('an unrelated descendant read cannot hide a directory constructor', () => {
  const rows = audit(`fn corpus() -> PathBuf {
PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../shared")
}
std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/data.json"));`,
  ['crates/example/**', 'shared/data.json']);
  assert.deepEqual(rows, [{ file, line: 2, path: 'shared', how: 'CARGO_MANIFEST_DIR' }]);
});

test('a shadowed local binding does not turn a fixture read into a repo read', () => {
  const rows = audit(`fn test() {
let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("local");
{ let path = temporary.path(); std::fs::read_to_string(path.join("fixture")); }
}`);
  assert.deepEqual(rows, []);
});

// A Rust test that runs a Python program reads what the program loads (2026-12-22: renaming a function in
// .claude/scripts/_lib/session.py turned eprfs-peer's berth test red while no eprfs key moved).
test('a named Python program brings what it imports and each file it builds from its own path', () => {
  const extra = {
    'tools/run': `#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
import runpy
ROOT = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "lib"))
from _pkg import (  # two names, one of them a module
    first as one,
    absent)
from _pkg.second import resolve; import beside
def later():
    from _pkg import lazy
    text = "from _pkg import quoted"  # import commented
    f'{ROOT}/data/formatted.json'
    return (Path(__file__).resolve().parents[1] / 'data/table.json').read_text()
DATA = os.path.join(ROOT, 'data')
runpy.run_path(os.path.join(DATA, "..", "scripts", "child.py"))
ROOTLESS = os.path.join(os.environ['ANY'], 'data/env.json')
TWICE = os.path.join(ROOT, 'data', 'one.json')
TWICE = os.environ['ANY']
open(TWICE)
`,
    'tools/beside.py': 'from . import sibling\n',
    'tools/sibling.py': '',
    'lib/_pkg/__init__.py': '',
    'lib/_pkg/first.py': 'from .third import x\n',
    'lib/_pkg/second.py': "PEER = Path(__file__).with_name('spare.py')\n",
    'lib/_pkg/third.py': 'import _pkg.first\n',
    'lib/_pkg/lazy.py': '',
    'lib/_pkg/quoted.py': '',
    'lib/_pkg/commented.py': '',
    'lib/_pkg/spare.py': '',
    'lib/unrelated.py': '',
    'scripts/child.py': "import first\nHERE = Path(__file__).parent\n(HERE / 'child.txt').read_text()\n",
    'scripts/child.txt': '',
    'data/table.json': '{}',
    'data/one.json': '{}',
    'data/env.json': '{}',
    'data/formatted.json': '{}',
    'data/program': '#!/bin/sh\nimport beside\n',
  };
  const run = path => readSet(fixture(`fn reads() {
    // gate-reads: ${path}
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Command::new("python3").arg(root.join(input));
  }`, undefined, extra));
  assert.deepEqual(run('tools/run'), { unresolved: [], paths: [
    'data/one.json', 'data/table.json', 'lib/_pkg/__init__.py', 'lib/_pkg/first.py', 'lib/_pkg/lazy.py', 'lib/_pkg/second.py',
    'lib/_pkg/spare.py', 'lib/_pkg/third.py', 'scripts/child.py', 'scripts/child.txt', 'tools/beside.py', 'tools/run', 'tools/sibling.py',
  ] });
  // A directory, a program in another language and a file that is not there bring nothing.
  for (const path of ['tools', 'data/program', 'tools/gone.py']) assert.deepEqual(run(path).paths, [path]);
});

test('Rust files outside the declared sources are not scanned', () => {
  assert.deepEqual(audit('', ['crates/example/**'], {
    'another/src/lib.rs': 'include_str!("../../undeclared.json");',
  }), []);
});

function realSources(name) {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const project = loadGateRegistry(repo).get(name);
  const manifest = JSON.parse(readFileSync(resolve(repo, project.manifestPath), 'utf8'));
  return [...new Set(project.steps.flatMap(step => manifest.steps[step].inputs.sources))];
}

// The REAL legs below read one repository: one read set per (project, sources) serves them all,
// as one preflight run memoizes it (gate-preflight.mjs memoRead). Results are only read.
const REAL_READ_SETS = new Map();
function repoReadSet(options) {
  const key = JSON.stringify([options.project?.name ?? null, options.sources]);
  if (!REAL_READ_SETS.has(key)) REAL_READ_SETS.set(key, readSet(options));
  return REAL_READ_SETS.get(key);
}

function realReadSet(name) {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const project = loadGateRegistry(repo).get(name);
  const manifest = JSON.parse(readFileSync(resolve(repo, project.manifestPath), 'utf8'));
  return repoReadSet({
    root: repo, project,
    sources: [...new Set(project.steps.flatMap(step => manifest.steps[step].inputs.sources))],
  });
}

test('default read-set options preserve the five device-runtime gate outputs byte for byte', () => {
  // 2026-11-27: each of the five gained one read, elohim/sdk/schemas/v1/enums/reach-reason.schema.json,
  // from eprfs-core's tests/schema_contract.rs (the schema pin), and nothing else moved.
  // 2026-11-28: cargo-bridge and jenkins-bridge each gained one read,
  // elohim/eprfs/epr-cli/tests/fixtures/feedback-store-lives.json, from epr-cli's
  // tests/feedback_store_lives.rs (the feedback store model's lives performed on the real store);
  // the other three did not move.
  // 2026-11-29: cargo-bridge and jenkins-bridge each gained one read,
  // elohim/sdk/schemas/v1/manifest/producer-declaration.schema.json, which epr-cli's
  // src/feedback/readings.rs embeds (the command checks a declaration against it before it reads
  // a release from one); the other three did not move.
  // 2026-11-29, the same landing: cargo-bridge and jenkins-bridge each gained one more read,
  // elohim/eprfs/epr-cli/tests/fixtures/carrier-record-argv.json, which epr-cli's carrier-record test
  // embeds (the carrier's exact arguments, run through the real verb). The two digests below are of the
  // combined tree: both reads, nothing removed, checked by diffing each read set against dev's.
  // 2026-11-30: elohim-ark, cargo-bridge and jenkins-bridge each gained one read,
  // genesis/orchestrator/scripts/build-note-epochs.json, which ark's brit_index.rs and epr-cli's
  // artifact/attestation.rs drift tests read (the brit build-note epochs the readers accept and the
  // one the writers write). Computed against dev 9436661fed: each read set with that one path removed
  // equals the digest it had; elohim-storage and steward-node did not move. A landing whose dev
  // also moves these digests (the signing-library batch) recomputes them.
  // 2026-11-30 (RUSTSEC-2026-0620 batch): all five gain elohim/epr/tests/vectors/keypairs.json
  // (vector_roundtrip.rs re-signs the recorded EPR vectors) and the frozen roster fixture
  // elohim/epr-rea/tests/fixtures/roster-2026-11-30.jsonl (roster_signatures.rs); cargo-bridge and
  // jenkins-bridge also gain epr-cli's elohim/eprfs/epr-cli/tests/fixtures/affiliation-signed-2026-11-30.jsonl.
  // The real records are copied into fixtures, never read live: the live roster and affiliations
  // files are appended at every enrolment or affiliation and would re-key these five on each append.
  // Replayed onto dev 22bca9e9d: nothing removed, checked by diffing each read set against that dev's
  // (elohim-storage and steward-node gain the first two paths only, the other three as stated).
  // 2026-12-01 (row 169): all five lose one read, elohim/epr-rea/tests/fixtures/roster-2026-11-30.jsonl.
  // Their steps now name elohim/epr-rea/src/** and its Cargo.toml in place of the crate's whole tree, so
  // the audit no longer scans the crate's tests/roster_signatures.rs for them: that test runs in the
  // crate's own gate (elohim-epr), which still keys on it. Nothing else moved and nothing was added,
  // checked by diffing each read set against dev 722a1bdf9's; the other fixture under that tests/,
  // depedge-before-to-resource.flows.jsonl, stays in all five because src/store.rs's test module reads it.
  // 2026-12-01 (interrupted-append fixtures): all five gain one read, the directory
  // elohim/epr-rea/tests/fixtures/feedback-interrupted, which the test module of epr-rea's
  // src/feedback_store/generation.rs walks (the form an interrupted append leaves, one directory per
  // fault stage, recovered by the recorder being built). The read is in src/ because the fault seam is
  // cfg(test) inside the crate. Computed against dev 60a9fb58b6ae: each read set with that one path
  // removed equals the digest it had. That a test fixture read from a cfg(test) module re-keys five
  // consumers' gates is the key-side half of backlog row 169 and is not cured here.
  // 2026-12-03: cargo-bridge and jenkins-bridge each gained one read,
  // elohim/eprfs/epr-cli/tests/fixtures/carry-watch-argv.json, which an epr-cli test embeds (the carry
  // watcher's exact arguments, run through the real verbs). Computed against dev 077e8500a5: each read
  // set with that one path removed equals the digest it had; elohim-storage, steward-node and
  // elohim-ark did not move.
  // 2026-12-05 (style-checker shadow): cargo-bridge and jenkins-bridge each gained three reads, the
  // successor crate's genesis/orchestrator/rust-style/shadow/{Cargo.lock,Cargo.toml,src/main.rs}, which
  // sit under the rust-style directory those two already read. Computed against dev c0d0b51b81: each
  // read set differs from that dev's by those three paths and nothing was removed; elohim-storage,
  // steward-node and elohim-ark did not move. So a change to the shadow crate re-keys both bridges.
  // 2026-12-05 (carrier notPublished slot): cargo-bridge and jenkins-bridge each gained one read,
  // elohim/eprfs/epr-cli/tests/fixtures/carrier-record-before-not-published.json, which carrier.rs's
  // test module embeds (a carrier record written before the slot existed). Computed against dev
  // 3e09f99938: each read set differs from that dev's by that one path and nothing was removed;
  // elohim-storage, steward-node and elohim-ark did not move.
  // 2026-12-09 (station identity, landing 1): cargo-bridge and jenkins-bridge each gained two reads,
  // elohim/eprfs/epr-cli/src/flow/gaps.rs and elohim/eprfs/epr-cli/src/flow/stations.rs, the
  // station-declaration readers the audit now finds in epr-cli's flow module. Computed against dev
  // b224e1bd71: each read set differs from that dev's by those two paths and nothing was removed;
  // elohim-storage, steward-node and elohim-ark did not move.
  // 2026-12-11 (stations file, landing 1 of the complete model): cargo-bridge and jenkins-bridge
  // each gained one read, the directory elohim/eprfs/epr-cli/tests/fixtures/stations, which
  // tests/flow_stations_file.rs reads (the declaration shapes and the two plans' real stations).
  // Computed against dev 3e064adb0a: each read set differs from that dev's by that one path and
  // nothing was removed; elohim-storage, steward-node and elohim-ark did not move.
  // 2026-12-12 (F1r consumer): cargo-bridge and jenkins-bridge each gained two reads,
  // elohim/eprfs/epr-cli/tests/fixtures/legacy-cite-fbac5e8a8.folded.json and
  // elohim/eprfs/epr-cli/tests/fixtures/produce-fbac5e8a8.folded.json, the real folded gate-verdict
  // records the derivation reader's tests embed by name (src/peer/verdict_derivation/tests.rs and
  // tests/peer.rs). A first form read them through a runtime-named path and so keyed both bridges on
  // the whole fixtures directory; the pin refused it. Computed against 3e555c3b1d (the producer, whose
  // five digests equal dev 1db0d18688's): each read set differs by those two paths and nothing was
  // removed; elohim-storage, steward-node and elohim-ark did not move.
  // 2026-12-12 (envelope topic): all five gained five reads, elohim/ark/core/src/{admission,
  // admission_words,enforce,limits,share}.rs, the new ark-core modules its cfg(test) purity boundary in
  // src/lib.rs embeds by name (the crate's own sources, scanned for denied packages). cargo-bridge and
  // jenkins-bridge also gained elohim/eprfs/epr-cli/src/device/device-offer.schema.json, which
  // src/device/capacity.rs embeds (the device offer is checked against it). Computed against dev
  // c4f4c241c8: each read set differs from that dev's by those paths and nothing was removed.
  // 2026-12-13: flow_parity.rs declares the fabric spec's station-is-a-stage-of-its-habits-process
  // and backlog-items-as-intents design documents. Against 5b71a9074, each bridge gained exactly
  // those two paths at 5f44eb6fd. The other three read sets are byte-identical.
  // 2026-12-13 (station records cross, local-ledger boundary): cargo-bridge and jenkins-bridge each
  // gained three reads: elohim/eprfs/epr-cli/src (the structural test that refuses a reader opening
  // the flow store around flow/ledger_view.rs walks the source tree), and the two specs the fabric
  // spec's 5.1 cites (2026-12-10 station spec, 2026-12-12 backlog-items design), which
  // flow_parity's cite-fingerprint test reads. elohim/eprfs/epr-cli was already in both sets, so the
  // src read adds no key cost. Computed against dev d984a3af07: each read set differs by those three
  // paths and nothing was removed; elohim-storage, steward-node and elohim-ark did not move. Then
  // elohim/eprfs/eprfs-peer/src was added by the transport raw-reads structural test
  // (eprfs-peer/tests/transport_raw_reads.rs), measured against 9ac913e9e1. Then
  // eprfs-peer/src/lib.rs and eprfs-peer/src/transport_store.rs were named by that test's check
  // that the transport read stays crate-private (both under eprfs-peer/src, so no key cost),
  // measured against e777536d9c. The rebase onto 3de35f15c6 merged the two re-pins: dev's
  // flow_parity declarations now supply the two spec reads, so this branch adds only the epr-cli
  // and eprfs-peer source reads, and the two bridge digests below were re-measured on the rebased
  // tree.
  // Replayed onto that dev: both moves hold; the three non-bridge digests are the envelope topic's,
  // and the two bridges carry both sets of added reads, computed at the replayed commit.
  // Replayed again onto 7269789149 (2026-12-14): dev's local-ledger and eprfs-peer reads and the
  // envelope topic's reads both hold; all five digests computed at the replayed commit.
  // 2026-12-14, envelope drift topic: each of the five gained one read,
  // elohim/ark/core/src/drift.rs, which ark-core's lib.rs boundary test reads through include_str!
  // (the purity scan covers every module); with that one path removed each set hashes to its
  // previous pin, so nothing else moved. The envelope shed topic added one more the same way,
  // elohim/ark/core/src/shed.rs; with it removed each set hashes to the drift pin.
  // 2026-12-15: placement's module boundary test embeds elohim/placement/core/src/live.rs.
  // Removing just that path reproduced the previous digest for each of the five sets.
  // 2026-12-16: both bridges embed storage-cc.sh, storage-floor.json and storage-sodium.json
  // through epr-cli. Removing just those reads reproduces both digests at 27ef96794.
  // 2026-12-17: both bridges embed storage_conformance.py through epr-cli.
  // Removing only that path restores the two digests at e746eb04d.
  // The network upgrade adds the iroh-gossip and swapvec READMEs to both nodes,
  // plus five embedded holochain_metrics JSON files to storage. Removing only
  // those vendor reads restores both pins at c3ef1baefd.
  // 2026-12-19: V2 embeds checks/src/scan.rs in its method. Removing only
  // genesis/orchestrator/rust-style/checks/src/scan.rs from both bridge
  // read sets reproduces their pins at 775fc562c89c. No unresolved reads.
  // 2026-12-21: both bridges gain four reads through epr-cli. Its view reader version
  // (src/view/mod.rs) embeds station_rollup.rs, ../flow/station_crossing.rs,
  // ../flow/station_files.rs and ../flow/sprint.rs for the station roll-up. Diffing each
  // read set against dev 6679558ca3: those four added, nothing removed, no unresolved
  // reads; the other three sets did not move.
  // 2026-12-22 (prose checker): cargo-bridge and jenkins-bridge each gained one read, the directory
  // elohim/eprfs/epr-cli/tests/fixtures/prose-rules, which epr-cli's src/prose/mod.rs test module
  // loads (fixture_rules and fixture_profiles: the fixture rule atoms, profiles and benchmark).
  // elohim/eprfs/epr-cli was already in both sets, so it adds no key cost. The live rules that
  // src/prose/tests.rs reads, elohim/sdk/schemas/v1/prose-rules, add no path: both sets already
  // held elohim/sdk/schemas/v1. Computed against dev 6a4374f0cd: each read set differs from that
  // dev's by that one path, nothing was removed and nothing is unresolved; elohim-storage,
  // steward-node and elohim-ark did not move.
  // 2026-12-22 (Python programs): cargo-bridge and jenkins-bridge each gained 28 reads, the files loaded by
  // the Python programs epr-cli's and eprfs-peer's tests run (berth, session_envelope_test.py) and the lens
  // directory and hooks session_envelope.rs now declares. Each read set without those 28 equals the digest
  // it had; elohim-storage, steward-node and elohim-ark did not move.
  // 2026-12-22 (state forms): cargo-bridge and jenkins-bridge each gained one read, the directory
  // elohim/eprfs/epr-cli/tests/fixtures/state-forms, the stored-form samples an epr-cli test reads.
  // Diffed against dev a9b3fd7a8: that one path added, nothing removed, nothing unresolved;
  // elohim-storage, steward-node and elohim-ark did not move.
  // 2026-12-23 (release vote check): elohim-storage and steward-node each gained one read,
  // elohim/elohim-storage/src/services/release_attestation/vote_cases.json, the vote cases a storage
  // test module embeds. Removing only that path reproduces both pins at e4bcbc19d; nothing is
  // unresolved, and the other three sets did not move.
  // 2026-12-23 (signed build notes): cargo-bridge and jenkins-bridge each gained four reads, the fixtures
  // build-note-v3.{cid,json,preimage.bin} and signed-verdict-row.json under elohim/eprfs/epr-cli/tests/fixtures,
  // which epr-cli's tests embed. Each read set without those four equals the digest it had at c450a494a;
  // nothing is unresolved, and elohim-storage, steward-node and elohim-ark did not move.
  // 2026-12-23 (carried measurement rows): cargo-bridge and jenkins-bridge each gained one read,
  // elohim/eprfs/epr-cli/tests/fixtures/measure-verdict-rows.json, the printed verdict rows epr-cli's
  // flow_gate_produce test embeds. Each read set without it equals the digest it had; nothing is
  // unresolved, and the other three did not move.
  // 2026-12-24 (graduation propose): cargo-bridge and jenkins-bridge each gained one read,
  // elohim/eprfs/epr-cli/tests/fixtures/graduation-frames.json, the signed-message samples an epr-cli
  // test embeds. Each read set without it equals the digest it had at 7589f3fa10; nothing is
  // unresolved, and the other three did not move.
  // 2026-12-24 (graduation accepted and projected): elohim-storage, steward-node, cargo-bridge and
  // jenkins-bridge each gained two reads, elohim/eprfs/epr-cli/tests/fixtures/graduation-passing-case.json
  // and graduation-decision-vectors.json, which elohim-storage's and epr-cli's graduation tests embed.
  // Each read set without those two equals the digest it had at a0e458aa01; nothing is unresolved, and
  // elohim-ark did not move.
  // 2026-12-26 (native fence check): cargo-bridge and jenkins-bridge each gained one read,
  // genesis/orchestrator/gate-fence-scope.json, the rule table that epr-cli's src/flow/gate_fence/tests.rs
  // embeds. Each read set without it equals the digest it had; nothing is unresolved, and the other
  // three did not move. So a change to that table re-keys both bridges.
  // 2026-12-30: both bridges gained planning-focus.json, planning-pilots.json and ten
  // shift inputs. Removing just those twelve restores each previous read set exactly.
  // Neither bridge has unresolved reads.
  const expected = new Map([
    ['elohim-storage', 'd2c747a649ec51bdf512a1ba98ea7ed2d7be1bf5e9000f0f7e67ccc84633e079'],
    ['steward-node', '71880e5df8ec21f7ab922cb880ac48829fc2e35a15be731f66d02b78b6dec89e'],
    ['elohim-ark', '9391ec9f8eebaacca2cfad5c23e7e0e3af6a0d3d3fc6ae60d6763dc1b7b5d9fd'],
    ['cargo-bridge', '18f1c27ebad277cb4525eb1c56c184128d5a353aa07177528f73391a3b6b2251'],
    ['jenkins-bridge', 'edbb09ca22ea9b4ce936f4f071797f69707a931e9a4ff547a2086ce5c916d366'],
  ]);
  for (const [name, digest] of expected) {
    const bytes = JSON.stringify(realReadSet(name));
    assert.equal(createHash('sha256').update(bytes).digest('hex'), digest, name);
  }
});

test('REAL eprfs names its governance walk as the .epr-meta file kind, not the whole repository', () => {
  const result = realReadSet('eprfs');
  assert.deepEqual(result.unresolved, []);
  assert.ok(result.paths.includes('genesis/agentic/agent-runtimes.json'));
  // The walk is a live-corpus leg: eprfs-live-corpus keys on it, the workspace gate skips it.
  const live = realReadSet('eprfs-live-corpus');
  assert.deepEqual(live.unresolved, []);
  assert.ok(live.paths.includes('**/.epr-meta'), 'the governance walk must remain visible as its file kind');
  assert.ok(!result.paths.includes('**/.epr-meta'), 'the workspace gate skips the live walk and must not key on it');
  for (const r of [result, live]) assert.ok(!r.paths.includes('.'), 'no eprfs read may name the whole repository');
  assert.ok(!result.unresolved.some(row => row.file.endsWith('/live_manifest_integrity.rs')));
  assert.ok(!result.unresolved.some(row => row.file.includes('/flow/memory/recall/')));
  for (const name of ['recall-contract', 'recall-semantic-index', 'recall-lexical-index']) {
    assert.ok(result.paths.includes(`.epr-meta/elohim/algorithms/${name}.json`));
  }
});

// Live key hole, closed 2026-12-22: each of these was opened by an eprfs test while a change to it moved
// neither the workspace key nor a crate key. The first list is what the audit follows from the program the
// test runs; the second is what the program reaches in a way it cannot follow, declared in session_envelope.rs.
test('REAL eprfs keys what the Python programs its tests run load', () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const covers = (paths, file) => paths.some(read => readCovers(read, file));
  const berth = ['genesis/agentic/bin/berth', '.claude/scripts/_lib/deadline.py', '.claude/scripts/_lib/session.py',
    '.claude/scripts/_lib/epr_client.py', '.claude/hooks/_observation.py', 'genesis/agentic/shift_lease.py'];
  const fixtureReads = [...berth, '.claude/hooks/memory-index-projection.py', '.claude/hooks/capability-tier-gate.py',
    '.claude/hooks/berth-session.py', '.claude/scripts/_lib/epr_meta.py', '.husky/prepare-commit-msg', 'justfile',
    'genesis/agentic/commit-attribution.py', 'genesis/agentic/compute/stage/stage-runner.template.sh'];
  const declared = ['.epr-meta/elohim/lenses/any-new-lens.json', '.epr-meta/elohim/algorithms/recall-contract.json',
    '.epr-meta/collective.json', '.eprfs/status/affiliations.jsonl',
    '.claude/hooks/load-project-context.py', '.claude/hooks/run-projection.py'];
  const project = loadGateRegistry(repo).get('eprfs');
  const member = name => repoReadSet({ root: repo, project, sources: [`elohim/eprfs/${name}/**`] });
  for (const [name, { paths, unresolved }, files] of [
    ['the workspace', realReadSet('eprfs'), [...fixtureReads, ...declared]],
    ['epr-cli', member('epr-cli'), [...fixtureReads, ...declared]],
    ['eprfs-peer', member('eprfs-peer'), berth],
  ]) {
    assert.deepEqual(unresolved, [], name);
    assert.deepEqual(files.filter(file => !covers(paths, file)), [], `${name} does not key on them`);
    for (const file of ['.claude/scripts/_lib/ci_trigger.py', '.claude/hooks/jenkinsfile-method-size.py', 'genesis/agentic/berth_test.py']) {
      assert.ok(!covers(paths, file), `${name} keys on ${file}, which nothing it runs loads`);
    }
  }
  // Every repository path the fixture spells after REPO or its script's root argument is one of them.
  const text = readFileSync(resolve(repo, 'genesis/agentic/session_envelope_test.py'), 'utf8');
  const spelled = [...text.matchAll(/(?:REPO\s*\/\s*|sys\.argv\[1\]\+)'\/?([^'\n]+)'/g)].map(m => m[1]).filter(path => existsSync(resolve(repo, path)));
  assert.ok(spelled.length >= 10, 'the fixture no longer spells its reads this way: read it again');
  const { paths } = member('epr-cli');
  assert.deepEqual([...new Set(spelled)].filter(path => path !== '.claude/hooks' && !covers(paths, path)), [],
    'declare it above the statement that runs the fixture (elohim/eprfs/epr-cli/tests/session_envelope.rs)');
});

test('exhaust promise rejects sources, recipe references and audited reads, including future files', () => {
  for (const input of ['.claude/data/future.jsonl', '.claude/data/**', '.claude/**', '.claude/**/*.jsonl', '**', '.']) {
    assert.deepEqual(exhaustInputs({ exhaust: GATE_EXHAUST, sources: [input] }), [input]);
  }
  assert.deepEqual(exhaustInputs({ exhaust: GATE_EXHAUST, reads: ['**/future.jsonl'] }), ['**/future.jsonl']);
  assert.deepEqual(exhaustInputs({ exhaust: GATE_EXHAUST, recipe: 'cat .claude/data/future.jsonl' }), ['.claude/data/future.jsonl']);
  assert.deepEqual(exhaustInputs({ exhaust: GATE_EXHAUST, reads: ['.claude/data/runtime-cursor.json'] }), ['.claude/data/runtime-cursor.json']);
  assert.deepEqual(exhaustInputs({ exhaust: GATE_EXHAUST, sources: ['**/*.rs', '.claude/data/failure-taxonomy.json'],
    recipe: '# explains .claude/data/foo.jsonl\nnode tests.mjs' }), []);
});

test('REAL every gate keeps declared sources, recipes and audited reads disjoint from exhaust', () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const files = readdirSync(resolve(repo, '.claude/data')).map(name => `.claude/data/${name}`);
  // With no project named, a Rust file's reads do not depend on which gate scans it, so each file
  // is read once and a gate's reads are the union over the files its sources cover (63 gates
  // re-scanned ~8000 files for ~2300). readSet's own Rust listing (and its error handling); the
  // guard holds the union equal to readSet itself on eprfs's 700 files.
  const rust = repositoryFiles(repo);
  const perFile = new Map();
  const readsOf = sources => [...new Set(rust.filter(f => sources.some(glob => globCovers(glob, f))).flatMap(f => {
    if (!perFile.has(f)) perFile.set(f, readSet({ root: repo, sources: [f], listFiles: () => [f] }).paths);
    return perFile.get(f);
  }))].sort();
  assert.deepEqual(readsOf(['elohim/eprfs/**']), repoReadSet({ root: repo, sources: ['elohim/eprfs/**'] }).paths,
    'a per-file union must equal readSet');
  const failures = [];
  for (const project of loadGateRegistry(repo).values()) {
    const manifest = JSON.parse(readFileSync(resolve(repo, project.manifestPath), 'utf8'));
    const sources = [...new Set(project.steps.flatMap(step => manifest.steps[step].inputs?.sources || []))];
    const reads = readsOf(sources);
    let recipe = '';
    if (project.run.kind !== 'attested') {
      const local = resolve(repo, project.dir, 'justfile');
      recipe = readFileSync(project.run.kind !== 'root-just' && existsSync(local) ? local : resolve(repo, 'justfile'), 'utf8');
    }
    const conflicts = exhaustInputs({ exhaust: GATE_EXHAUST, files, sources, reads, recipe });
    if (conflicts.length) failures.push({ project: project.name, conflicts });
  }
  assert.deepEqual(failures, [], 'remove a real input from GATE_EXHAUST; never silently ignore it');
});

const isPythonTest = path => /(?:^|\/)(?:test_[^/]*|[^/]*[._]test)\.py$/.test(path);

test('Python test names include prefix and suffix conventions', () => {
  for (const name of ['test_future.py', 'future_test.py', 'future.test.py', 'a/b/test_future.py']) assert.equal(isPythonTest(name), true, name);
  for (const name of ['future.py', 'futuretest.py', 'test_future.mjs', 'test_dir/helper.py']) assert.equal(isPythonTest(name), false, name);
});

// The push hook runs these itself, with no gate project: any push that changes .claude/scripts/.
const HOOK_RUN_PYTHON_TESTS = '.claude/scripts/_lib/__tests__';
const HOOK_RUN_GLOBS = ['*_test.py', 'test_*.py'].map(name => `${HOOK_RUN_PYTHON_TESTS}/${name}`);

// No gate selects these and nothing runs them (backlog steward-device-arrival-open-items row 121).
// Take a file off this list when a gate project owns it. Never add one: give a new test an owner.
const PYTHON_TESTS_NOTHING_RUNS = [
  '.claude/scripts/__tests__/habits_project_ruling_test.py',
  '.claude/scripts/__tests__/live_ledger_last_row_test.py',
  '.claude/scripts/__tests__/measure_fold_test.py',
  '.claude/scripts/__tests__/valueflow_observer_test.py',
  '.claude/scripts/lint/tests/test_pii_public_entry_lint.py',
  '.epr-meta/elohim/lenses/__tests__/lens_declaration_test.py',
  'elohim/sdk/domains/elohim-agent/scripts/brit-first.test.py',
  // `pnpm test:f3` runs these by hand, with a built F3_BIN.
  'genesis/a2o/scripts/f3/test_authority.py',
  'genesis/a2o/scripts/f3/test_pack_trial.py',
  'genesis/a2o/scripts/f3/test_private_pack.py',
  'genesis/a2o/scripts/f3/test_receive.py',
  'genesis/a2o/scripts/f3/test_request.py',
  'genesis/docs/superpowers/sprints/2026-11-05-regenesis-1/tools/test_codemod.py',
  'genesis/docs/superpowers/sprints/2026-11-07-artifact-store/test_f2r_preflight.py',
  'genesis/research/commons-flow-sim/test_flow.py',
];

// A wide source such as genesis/docs/** selects a gate for a file; it is no sign that the gate runs
// it. A source owns a test when it names Python files, or the test's own directory (or its parent,
// for tests/ and __tests__/). Whether the recipe really runs the file is not checked here.
const ownsPythonTest = (source, file) => {
  if (!matchesGlob(file, source)) return false;
  if (source.endsWith('.py') && !source.includes('**')) return true;
  const named = source.split('/').slice(0, source.split('/').findIndex(part => part.includes('*'))).join('/');
  const home = dirname(file);
  return named === home || (/^(?:tests|__tests__)$/.test(basename(home)) && named === dirname(home));
};

const pythonTestsWithoutOwner = (files, sources) => files.filter(isPythonTest)
  .filter(file => !HOOK_RUN_GLOBS.some(glob => matchesGlob(file, glob)))
  .filter(file => !sources.some(source => ownsPythonTest(source, file))).sort();

test('a Python test in any directory needs an owner', () => {
  const files = ['new/place/test_a.py', 'owned/b_test.py', `${HOOK_RUN_PYTHON_TESTS}/c_test.py`, 'new/place/helper.py'];
  assert.deepEqual(pythonTestsWithoutOwner(files, ['owned/**']), ['new/place/test_a.py']);
});

test('the push hook owns only the names it runs', () => {
  const names = ['a_test.py', 'test_a.py', 'a.test.py', 'deeper/a_test.py'].map(name => `${HOOK_RUN_PYTHON_TESTS}/${name}`);
  assert.deepEqual(pythonTestsWithoutOwner(names, []), names.slice(2));
});

test('a wide source does not own a Python test', () => {
  const file = 'a/b/tests/test_c.py';
  for (const wide of ['**', '**/*.py', '**/tests/**', 'a/**']) assert.deepEqual(pythonTestsWithoutOwner([file], [wide]), [file], wide);
  for (const named of [file, 'a/b/tests/*.py', 'a/b/tests/**', 'a/b/**']) assert.deepEqual(pythonTestsWithoutOwner([file], [named]), [], named);
});

test('every tracked Python test has a gate-project source owner', () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const listed = spawnSync('git', ['ls-files', '-z', '--cached', '--', '*.py'], {
    cwd: repo, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
  });
  assert.equal(listed.status, 0, listed.stderr);
  const files = listed.stdout.split('\0').filter(Boolean);
  const sources = [...loadGateRegistry(repo).values()].flatMap(project => {
    const manifest = JSON.parse(readFileSync(resolve(repo, project.manifestPath), 'utf8'));
    return [...(project.inputs?.sources || []),
      ...project.steps.flatMap(step => manifest.steps[step]?.inputs?.sources || [])];
  });
  assert.deepEqual(pythonTestsWithoutOwner(files, sources), PYTHON_TESTS_NOTHING_RUNS,
    'add a new Python test to one gate project inputs.sources and run it in that gate recipe');
  assert.ok(files.some(file => isPythonTest(file) && dirname(file) === HOOK_RUN_PYTHON_TESTS));
  const hook = readFileSync(resolve(repo, '.husky/pre-push.bash'), 'utf8');
  for (const glob of HOOK_RUN_GLOBS) assert.ok(hook.includes(glob), `the push hook no longer runs ${glob}`);
});

// One list with the preflight that runs this same assertion before the gates (gate-preflight.mjs).
for (const name of NAMED_READ_SET_PROJECTS) {
  test(`REAL ${name} read set has no unresolved reads or repository-wide path`, () => {
    const result = realReadSet(name);
    assert.deepEqual(result.unresolved, []);
    assert.ok(!result.paths.includes('.'));
    assert.ok(result.paths.includes('elohim/sdk/schemas/v1/feedback-signals'));
    // The shared-crate reads below belong to the three runtime services; elohim-epr and eprfs
    // read neither the render fixtures nor the canon-lift sources through those crates.
    if (!['elohim-epr', 'eprfs'].includes(name)) {
      assert.ok(result.paths.includes('.claude/epr-meta/policies.yaml'));
      assert.ok(result.paths.includes('.claude/epr-meta/concerns.yaml'));
      assert.ok(result.paths.includes('elohim/elohim-render/fixtures'));
    }
    if (name === 'elohim-storage') {
      for (const path of ['elohim/sdk/schemas/v1', 'elohim/sdk/domains',
        'genesis/orchestrator/manifests/runtime', 'genesis/orchestrator/data/deployments.json',
        'scripts/ci/conductor-split-budget.sh']) assert.ok(result.paths.includes(path), path);
    }
  });
}

// A habit delta re-projects genesis/manifests/habits.yaml. While eprfs keyed on the whole
// directory, every delta in the repository re-ran the eprfs workspace gate (1323 s on 9be1cb048).
test('eprfs-live-corpus keys on each cluster-state manifest and never on the habits projection', () => {
  const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const { paths, unresolved } = realReadSet('eprfs-live-corpus');
  assert.deepEqual(unresolved, []);
  assert.equal(repoReadSet({ root: ROOT, sources: ['elohim/eprfs/**'] }).paths.some(read => readCovers(read, 'genesis/manifests/habits.yaml')),
    false, 'no eprfs scan, scoped or not, may cover the habits projection');
  const covered = file => paths.some(read => readCovers(read, file));
  assert.equal(covered('genesis/manifests/habits.yaml'), false,
    'a read covers genesis/manifests/habits.yaml: name the files read, not the directory');
  const manifests = readdirSync(resolve(ROOT, 'genesis/manifests'))
    .filter(name => /^cluster-state.*\.yaml$/.test(name));
  assert.ok(manifests.length >= 2, 'the cluster-state manifests are absent: the listing is broken');
  for (const name of manifests) {
    assert.ok(covered(`genesis/manifests/${name}`),
      `genesis/manifests/${name} is unnamed: add its gate-reads line in epr-cli/tests/flow_scope.rs`);
  }
});

// Row 7's receipt on the real tree: a documentation edit falls outside every eprfs workspace read
// and inside the live-corpus project's, so only eprfs-live-corpus re-keys for it.
test('REAL a documentation edit re-keys eprfs-live-corpus and never the eprfs workspace gate', () => {
  const workspace = realReadSet('eprfs');
  const live = realReadSet('eprfs-live-corpus');
  const covers = (reads, file) => reads.paths.some(read => readCovers(read, file));
  for (const file of [
    'genesis/docs/superpowers/sprints/2026-11-17-scratch-sprint-journal.md',
    'genesis/docs/content/elohim-protocol/scratch.md',
    '.claude/memory/scratch-note.md',
    'elohim/sdk/CLAUDE.md',
    'genesis/a2o/features/devflow/scratch.feature',
    'genesis/research/scratch.md',
    'elohim/eprfs/.epr-meta',
  ]) {
    assert.ok(!covers(workspace, file), `the eprfs workspace key reads ${file}`);
    assert.ok(covers(live, file), `eprfs-live-corpus does not key on ${file}`);
  }
});

test('REAL every gate-reads(<project>) scope names a registered gate project whose sources scan the file', () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const registry = loadGateRegistry(repo);
  const scanned = name => {
    const project = registry.get(name);
    const manifest = JSON.parse(readFileSync(resolve(repo, project.manifestPath), 'utf8'));
    return [...new Set(project.steps.flatMap(step => manifest.steps[step].inputs?.sources || []))];
  };
  const failures = [];
  let scopes = 0;
  const walk = dir => {
    for (const entry of readdirSync(resolve(repo, dir), { withFileTypes: true })) {
      const rel = `${dir}/${entry.name}`;
      if (entry.isDirectory()) { if (!['target', 'node_modules', 'fixtures'].includes(entry.name)) walk(rel); continue; }
      if (!entry.name.endsWith('.rs')) continue;
      for (const { project, line } of declarationScopes(readFileSync(resolve(repo, rel), 'utf8'))) {
        scopes += 1;
        // A misspelt scope would drop the read from every key: refuse it.
        if (!registry.has(project)) failures.push(`${rel}:${line} names unknown gate project ${project}`);
        else if (!scanned(project).some(glob => globCovers(glob, rel))) failures.push(`${rel}:${line}: ${project} does not scan this file`);
      }
    }
  };
  walk('elohim/eprfs');
  assert.ok(scopes >= 20, `only ${scopes} scoped declarations found: the live-corpus legs lost their scope`);
  assert.deepEqual(failures, []);
});

test('REAL every gate-reads(<project>) path is a selecting input of that gate project', () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const registry = loadGateRegistry(repo);
  const submodules = [...readFileSync(resolve(repo, '.gitmodules'), 'utf8').matchAll(/^\s*path\s*=\s*(\S+)\s*$/gm)]
    .map(match => match[1]);
  const failures = [];
  let scopes = 0;
  for (const file of repositoryFiles(repo)) {
    for (const { project: name, path, line } of declarationScopes(readFileSync(resolve(repo, file), 'utf8'))) {
      scopes += 1;
      const project = registry.get(name);
      if (!project) continue; // The registration contract above owns this diagnostic.
      // A superproject change set names only a submodule's gitlink, never a file below it, so a
      // declaration inside that path cannot select a superproject gate and is outside this contract.
      if (submodules.some(submodule => path === submodule || path.startsWith(`${submodule}/`))) continue;
      let probe = path;
      if (isReadPattern(path)) probe = `gate-read-probe/${path.slice(3)}`;
      else if (existsSync(resolve(repo, path)) && statSync(resolve(repo, path)).isDirectory()) probe = `${path}/gate-read-probe`;
      // A project-local, non-governance read may be selected by the borrowed step that scans its
      // tree. Governance reads need a gate-project input or a step source that explicitly crosses
      // `.epr-meta`, because a broad step glob is withheld from both path and oracle selection.
      const manifest = JSON.parse(readFileSync(resolve(repo, project.manifestPath), 'utf8'));
      const governance = isGovernancePath(path) || isGovernancePath(probe);
      const localSources = !governance && globCovers(`${project.dir}/**`, path)
        ? project.steps.flatMap(step => manifest.steps[step].inputs?.sources || [])
        : [];
      const sources = [...localSources, ...(project.inputs?.sources || [])];
      const ownSteps = Object.fromEntries(project.steps.map(step => [step, manifest.steps[step]]));
      const explicitlyNamedByStep = governance
        && oracleFilesFor([{ content: { steps: ownSteps } }], [probe]).includes(probe);
      if (!explicitlyNamedByStep && !sources.some(source => picomatch(source)(probe))) {
        failures.push(`${file}:${line}: ${name} input sources do not cover ${path}`);
      }
    }
  }
  assert.ok(scopes >= 20, `only ${scopes} scoped declarations found: the audit scan lost its scopes`);
  assert.deepEqual(failures, []);
});

test('a step source with a glob ahead of .epr-meta names no package and hands nothing to the oracle', () => {
  const atom = 'elohim/epr/.epr-meta/private-feedback-loop.habit.md';
  for (const source of ['**/.epr-meta/**', 'elohim/**/.epr-meta/*.habit.md', './**/.epr-meta', '*/.epr-meta/**', 'elohim/*/.epr-meta/x.json', 'elohim/{epr,eprfs}/.epr-meta/**', 'elohim/ep?/.epr-meta/**']) {
    assert.equal(broadGovernancePattern(source), true, source);
    const manifests = [{ content: { steps: { broad: { inputs: { sources: [source] } } } } }];
    assert.deepEqual(oracleFilesFor(manifests, [atom]), [], source);
  }
  for (const source of ['elohim/epr/.epr-meta/**', '.epr-meta/collective.json', 'elohim/epr/.epr-meta/*.json', 'src/**']) {
    assert.equal(broadGovernancePattern(source), false, source);
  }
  const named = [{ content: { steps: { named: { inputs: { sources: ['elohim/epr/.epr-meta/**'] } } } } }];
  assert.deepEqual(oracleFilesFor(named, [atom]), [atom]);
});

test('REAL every governance step source is handed to the oracle or owned by its gate project', () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const manifests = loadManifests(repo);
  const failures = [];
  let patterns = 0;
  for (const manifest of manifests) {
    for (const [stepName, step] of Object.entries(manifest.content.steps || {})) {
      for (const source of step.inputs?.sources || []) {
        if (!source.replace(/^\.\//, '').split('/').includes('.epr-meta')) continue;
        patterns += 1;
        if (broadGovernancePattern(source)) {
          failures.push(`${manifest.path}: ${stepName} source ${source} has a glob ahead of .epr-meta; name the package, or move it to the gate project's own inputs`);
          continue;
        }
        const scan = picomatch.scan(source);
        const probe = scan.isGlob ? `${scan.base}/gate-read-probe` : source;
        if (!picomatch(source)(probe)) {
          failures.push(`${manifest.path}: ${stepName} probe ${probe} does not match ${source}`);
          continue;
        }
        const handed = oracleFilesFor(manifests, [probe]).includes(probe);
        const projects = Object.values(manifest.content.gate?.projects || {})
          .filter(project => (project.steps || []).includes(stepName));
        const owned = projects.some(project => (project.inputs?.sources || []).some(pattern => picomatch(pattern)(probe)));
        if (!handed && !owned) failures.push(`${manifest.path}: ${stepName} leaves ${source} unselectable`);
      }
    }
  }
  assert.ok(patterns >= 7, `only ${patterns} governance step-source patterns found`);
  assert.deepEqual(failures, []);
});

// The Rust side keeps its own reader of these lines (epr-cli tests/common/mod.rs
// assert_declared_reads); the scoped form once reached the audit and not it (S2 red, 2026-11-17).
// One fixture pins the grammar both must accept; flow_cites.rs reads the same rows.
test('the gate-reads grammar fixture shared with the Rust reader parses as declared', () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const rows = readFileSync(resolve(repo, 'elohim/eprfs/epr-cli/tests/fixtures/gate-reads-grammar.tsv'), 'utf8')
    .split('\n').filter(row => row && !row.startsWith('#'));
  assert.ok(rows.length >= 10, 'the grammar fixture lost its rows');
  for (const row of rows) {
    const [verdict, path, ...rest] = row.split('\t');
    const line = rest.join('\t');
    const parsed = declarationsIn(`${line}\n`).map(d => d.path);
    if (verdict === 'declares') assert.deepEqual(parsed, [path], line);
    else {
      assert.equal(verdict, 'none', row);
      assert.deepEqual(parsed, [], line);
    }
  }
});

// ── E9: real reads that only another crate's test read kept in the key, now named at their home ─
// Each is checked with the project's OWN files as the only sources, so no dependency's test can
// be what covers it.
for (const [name, own, files] of [
  ['eprfs', ['elohim/eprfs/**'], ['.epr-meta/elohim/algorithms/embedding-models/all-minilm-l6-v2.json']],
  ['eprfs-live-corpus', ['elohim/eprfs/**'], [
    '.epr-meta/elohim/algorithms/embedding-models/all-minilm-l6-v2.json', 'genesis/manifests/cluster-state.yaml',
    'elohim/holochain/dna/mishpat/zomes/mishpat/src/commitments.rs', 'genesis/agentic/pool-policy.json',
  ]],
  ['doorway', ['doorway/doorway-service/**'], ['elohim/sdk/schemas/v1/views/auth-response.schema.json']],
]) {
  test(`E9 REAL: ${name} covers its own reads (${files.length}) without another crate's test`, () => {
    const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
    const result = readSet({ root: repo, project: loadGateRegistry(repo).get(name), sources: own });
    assert.deepEqual(result.unresolved, []);
    for (const file of files) assert.ok(result.paths.some(read => readCovers(read, file)), `${name}: ${file}`);
  });
}

test('E11 REAL: the read E9 found only the whole tree covering is a declared read of the suite now', () => {
  // E9 keyed orchestrator on the whole tree: its suite read this schema, which neither its sources
  // nor its Rust reads cover. E11: the suite list declares it, the named half runs where only
  // declared bytes exist, and only the files whose reads cannot be named (orchestrator-tree) keep
  // the whole-tree key.
  assert.ok(!UNAUDITED_RECIPE_PROJECTS.includes('orchestrator'));
  assert.ok(UNAUDITED_RECIPE_PROJECTS.includes('orchestrator-tree'));
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const schema = 'elohim/sdk/schemas/v1/gate-live-event.schema.json';
  assert.match(readFileSync(resolve(repo, 'genesis/orchestrator/gate-live-schema.test.mjs'), 'utf8'), /gate-live-event\.schema\.json/);
  assert.ok(!realSources('orchestrator').some(glob => globCovers(glob, schema)), 'still not a step source');
  const list = SUITE_READ_LISTS.orchestrator;
  const reads = suiteReadSet(readFileSync(resolve(repo, list), 'utf8'), list);
  assert.deepEqual(reads.unresolved, []);
  assert.ok(reads.paths.some(read => readCovers(read, schema)), 'the suite list names it');
});

test('suiteReadSet: declared reads, named files outside the list dir, the install reads; tree files contribute nothing', () => {
  const text = JSON.stringify({ groups: [{ runner: 'node', files: [
    { file: 'a.test.mjs', reads: ['shared/x.json', '**/build-manifest.json'] },
    { file: '../agentic/b.test.mjs', reads: [] },
    { file: '../../scripts/ci/c.test.mjs', reads: ['scripts/ci'] },
    { file: 'd.test.mjs', tree: 'reads the tree', reads: ['never/keyed.json'] }] }] });
  assert.deepEqual(suiteReadSet(text, 'genesis/orchestrator/suite-reads.json'), {
    paths: ['**/build-manifest.json', '.npmrc', 'genesis/agentic/b.test.mjs', 'package.json', 'pnpm-lock.yaml', 'pnpm-workspace.yaml',
      'scripts/ci', 'scripts/ci/c.test.mjs', 'shared/x.json'],
    unresolved: [],
  });
  for (const bad of ['not json', '{}', JSON.stringify({ groups: [{ files: [{ file: 'a.test.mjs' }] }] })]) {
    assert.equal(suiteReadSet(bad, 'genesis/orchestrator/suite-reads.json'), null, bad);
  }
});

// ── Row 169: a consumer may select on elohim/epr-rea/src/** and Cargo.toml alone ────────────────
// Narrowing a consumer step's source from the crate's whole tree to its src/ and Cargo.toml is
// safe only while three things hold. Each leg below goes red when one stops holding, and the
// cure is then to widen the consumers' sources again (or name the new input in them), never to
// relax the leg.
const EPR_REA = 'elohim/epr-rea';
// Tracked files of the crate outside src/ and tests/ that no build compiles. A build.rs, a
// benches/ or examples/ target, or any other new top-level file is not here on purpose.
const EPR_REA_UNCOMPILED = Object.freeze(['.epr-meta', 'Cargo.toml', 'README.md', 'seam-registry.yaml']);
// Files outside the crate that name a path under its tests/ as a selection input or in a
// comment, and read nothing there.
const EPR_REA_TESTS_MENTIONS = Object.freeze([
  // Captured closure material lists the paths that were hashed on the device.
  // The evidence files are compared as bytes and never open the paths they name.
  'genesis/docs/superpowers/specs/evidence/2026-12-05-jenkins-carrier/eprfs.json',
  'genesis/docs/superpowers/specs/evidence/2026-12-05-jenkins-carrier/settled-eprfs.json',
  // The habit register's projection carries each habit's newest ledger line as prose, and a line may
  // name a test by its path (private-feedback-loop's of 2026-12-01 names epr-rea's tests/feedback_forms.rs).
  // The projection reads no file it names.
  'genesis/manifests/habits.yaml',
  'genesis/orchestrator/fleet-roll-guard.test.mjs',
  'genesis/orchestrator/gate-input-audit.test.mjs',
  // Asks whether a formatted file is in the three bridges' keys; it names one and opens none.
  'genesis/orchestrator/gate-read-narrow.test.mjs',
  'genesis/orchestrator/graph-walker.test.mjs',
]);
// What a build, a gate or a pipeline reads; documents and append-only records are not scanned.
const BUILD_READ_KIND = /(?:\.(?:rs|toml|lock|json|mjs|cjs|js|ts|sh|bash|py|ya?ml|nix|groovy)|(?:^|\/)(?:justfile|Jenkinsfile[^/]*|Dockerfile[^/]*))$/;

function repoRoot() {
  return resolve(dirname(fileURLToPath(import.meta.url)), '../..');
}

function gitLines(args) {
  const result = spawnSync('git', args, { cwd: repoRoot(), encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  // git grep exits 1 when nothing matches.
  if (result.status !== 0 && !(args[0] === 'grep' && result.status === 1)) {
    throw new Error(result.error?.message || result.stderr || `git ${args[0]} failed`);
  }
  return result.stdout.split('\0').filter(Boolean);
}

/** Rust source with comments and literal bodies blanked, offsets kept, and each string literal's span. */
function rustCode(text) {
  const out = text.split('');
  const strings = [];
  const blank = (from, to) => { for (let k = from; k < to; k++) if (out[k] !== '\n') out[k] = ' '; };
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    if (c === '/' && text[i + 1] === '/') {
      const end = text.indexOf('\n', i); const to = end === -1 ? text.length : end;
      blank(i, to); i = to; continue;
    }
    if (c === '/' && text[i + 1] === '*') {
      let depth = 1, k = i + 2;
      while (k < text.length && depth > 0) {
        if (text[k] === '/' && text[k + 1] === '*') { depth++; k += 2; } else if (text[k] === '*' && text[k + 1] === '/') { depth--; k += 2; } else k++;
      }
      blank(i, k); i = k; continue;
    }
    const raw = /^b?r(#*)"/.exec(text.slice(i, i + 40));
    if (raw && !/[A-Za-z0-9_]/.test(text[i - 1] ?? '')) {
      const open = i + raw[0].length, close = text.indexOf(`"${raw[1]}`, open);
      const end = close === -1 ? text.length : close;
      strings.push({ start: i, end: end + 1 + raw[1].length, value: text.slice(open, end) });
      blank(open, end); i = end + 1 + raw[1].length; continue;
    }
    if (c === '"') {
      let k = i + 1;
      while (k < text.length && text[k] !== '"') k += text[k] === '\\' ? 2 : 1;
      strings.push({ start: i, end: k + 1, value: text.slice(i + 1, k) });
      blank(i + 1, k); i = k + 1; continue;
    }
    if (c === "'") {
      const ch = /^'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^\\'])'/.exec(text.slice(i, i + 16));
      if (ch) { blank(i + 1, i + ch[0].length - 1); i += ch[0].length; continue; }
    }
    i++;
  }
  return { code: out.join(''), strings };
}

/** Spans of every `#[cfg(test)] mod <name> { … }` in blanked Rust source. */
function cfgTestModules(code) {
  const spans = [];
  const head = /#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\](?:\s*#\s*\[[^\]]*\])*\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+[A-Za-z_][A-Za-z0-9_]*\s*\{/g;
  for (let m; (m = head.exec(code));) {
    let depth = 1, k = head.lastIndex;
    while (k < code.length && depth > 0) { if (code[k] === '{') depth++; else if (code[k] === '}') depth--; k++; }
    spans.push([m.index, k]);
  }
  return spans;
}

/**
 * Compile-time reads of one Rust source that leave `srcDir`: every `include_str!`, `include_bytes!`,
 * `include!` and `#[path = …]`, with where it resolves and whether a `#[cfg(test)]` module holds it.
 * An argument that is not one string literal resolves to null: it cannot be judged, so it counts.
 */
function compileReadsLeavingSrc(file, text, srcDir) {
  const { code, strings } = rustCode(text);
  const modules = cfgTestModules(code);
  const literalAt = at => strings.find(s => s.start === at + code.slice(at).search(/\S/));
  const rows = [];
  const add = (index, how, literal, literalOnly) => {
    const target = literal && literalOnly ? resolve('/', dirname(file), literal.value).slice(1) : null;
    if (target && (target === srcDir || target.startsWith(`${srcDir}/`))) return;
    rows.push({
      file, line: code.slice(0, index).split('\n').length, how, target,
      inCfgTest: modules.some(([from, to]) => index >= from && index < to),
    });
  };
  for (const m of code.matchAll(/\b(include_str|include_bytes|include)\s*!\s*[([{]/g)) {
    const at = m.index + m[0].length, literal = literalAt(at);
    add(m.index, m[1], literal, Boolean(literal) && /^\s*,?\s*[)\]}]/.test(code.slice(literal.end)));
  }
  for (const m of code.matchAll(/#\s*!?\s*\[\s*path\s*=/g)) {
    const at = m.index + m[0].length, literal = literalAt(at);
    add(m.index, 'path', literal, Boolean(literal) && /^\s*\]/.test(code.slice(literal.end)));
  }
  return rows;
}

test('compile-time reads leaving src are found, and only a #[cfg(test)] module excuses one', () => {
  const text = `// include_str!("../tests/commented.json")
const NOTE: &str = "include_str!(\\"../tests/in-a-string.json\\")";
const INSIDE: &str = include_str!("data/inside.json");
const LEAK: &str = include_str!("../tests/fixtures/leak.json");
#[path = "../tests/support/shared.rs"]
mod shared;
const BUILT: &str = include_str!(concat!(env!("OUT_DIR"), "/x.rs"));
#[cfg(test)]
mod tests {
    fn brace() -> char { '{' }
    #[test]
    fn reads() { let _ = include_bytes!("../tests/fixtures/ok.bin"); }
}
#[cfg(test)]
const LOOSE: &str = include_str!("../tests/fixtures/loose.json");
`;
  assert.deepEqual(compileReadsLeavingSrc('crates/example/src/lib.rs', text, 'crates/example/src'), [
    { file: 'crates/example/src/lib.rs', line: 4, how: 'include_str', target: 'crates/example/tests/fixtures/leak.json', inCfgTest: false },
    { file: 'crates/example/src/lib.rs', line: 7, how: 'include_str', target: null, inCfgTest: false },
    { file: 'crates/example/src/lib.rs', line: 12, how: 'include_bytes', target: 'crates/example/tests/fixtures/ok.bin', inCfgTest: true },
    { file: 'crates/example/src/lib.rs', line: 15, how: 'include_str', target: 'crates/example/tests/fixtures/loose.json', inCfgTest: false },
    { file: 'crates/example/src/lib.rs', line: 5, how: 'path', target: 'crates/example/tests/support/shared.rs', inCfgTest: false },
  ]);
});

test('REAL row 169: every epr-rea file outside src/ and tests/ is a named uncompiled file, and Cargo.toml names no build script', () => {
  const files = gitLines(['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', EPR_REA])
    .filter(path => existsSync(resolve(repoRoot(), path)));
  assert.ok(files.includes(`${EPR_REA}/src/lib.rs`), 'the crate is where this guard looks');
  const unexpected = files.map(path => path.slice(EPR_REA.length + 1))
    .filter(path => !path.startsWith('src/') && !path.startsWith('tests/') && !EPR_REA_UNCOMPILED.includes(path));
  assert.deepEqual(unexpected, [],
    'a new file outside src/ and tests/ may be a build input (build.rs, benches/, examples/): name it in the consumer steps\' sources, or in EPR_REA_UNCOMPILED when nothing compiles it');
  const cargo = readFileSync(resolve(repoRoot(), EPR_REA, 'Cargo.toml'), 'utf8').replace(/#.*$/gm, '');
  assert.doesNotMatch(cargo, /^\s*build\s*=/m, 'a build script is a build input outside src/');
  // A target's `path` (lib, bin, example, bench, test) may name src/ or tests/ only; a dependency's
  // `path` sits inside braces or a [dependencies.*] table and is another crate's tree.
  const targetPaths = [...cargo.matchAll(/^\s*path\s*=\s*"([^"]*)"/gm)].map(m => m[1]);
  assert.deepEqual(targetPaths.filter(path => !/^(?:src|tests)\//.test(path)), []);
});

test('REAL row 169: epr-rea src reaches outside src only from inside a #[cfg(test)] module', () => {
  const srcDir = `${EPR_REA}/src`;
  const sources = gitLines(['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', `${srcDir}/*.rs`])
    .filter(path => existsSync(resolve(repoRoot(), path)));
  const reads = sources.flatMap(file => compileReadsLeavingSrc(file, readFileSync(resolve(repoRoot(), file), 'utf8'), srcDir));
  // The two known fixture reads, both in store.rs's test module; found, so the scan is not blind.
  const fixture = `${EPR_REA}/tests/fixtures/depedge-before-to-resource.flows.jsonl`;
  assert.equal(reads.filter(row => row.file === `${srcDir}/store.rs` && row.target === fixture && row.inCfgTest).length, 2);
  assert.deepEqual(reads.filter(row => !row.inCfgTest), [],
    'a non-test build of epr-rea would read a file the consumer steps no longer select on');
});

test('REAL row 169: nothing outside epr-rea that a build or gate reads names a path under its tests/', () => {
  const mentions = gitLines(['grep', '-z', '-l', '-I', '--untracked', '-F', '-e', 'epr-rea/tests', '--', '.', `:(exclude)${EPR_REA}`])
    .filter(path => BUILD_READ_KIND.test(path));
  assert.deepEqual(mentions.filter(path => !EPR_REA_TESTS_MENTIONS.includes(path)).sort(), [],
    'a reader of epr-rea/tests outside the crate makes those files an input of its own step: name them in that step\'s sources; a file that only names the path goes in EPR_REA_TESTS_MENTIONS');
});

test('the device epr readers are the files under a dir that declare it, narrowed to a suite list', t => {
  const { mkdtempSync, mkdirSync, writeFileSync, rmSync } = process.getBuiltinModule('node:fs');
  const { tmpdir } = process.getBuiltinModule('node:os');
  const root = mkdtempSync(resolve(tmpdir(), 'device-epr-readers-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (...args) => assert.equal(spawnSync('git', args, { cwd: root, encoding: 'utf8' }).status, 0, args.join(' '));
  git('init', '-q');
  mkdirSync(resolve(root, 'gate'), { recursive: true });
  mkdirSync(resolve(root, 'other'), { recursive: true });
  writeFileSync(resolve(root, 'gate/a.test.mjs'), `// ${DEVICE_EPR_MARKER}\nimport { deviceHead } from './device-epr.mjs';\n`);
  writeFileSync(resolve(root, 'gate/b.test.mjs'), "import { deviceHead } from './device-epr.mjs';\n");
  writeFileSync(resolve(root, 'gate/c_test.py'), `# ${DEVICE_EPR_MARKER}\n`);
  writeFileSync(resolve(root, 'other/d.test.mjs'), `// ${DEVICE_EPR_MARKER}\n`);
  git('add', '.');
  git('-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-qm', 'x');
  assert.deepEqual(deviceEprReaders({ root, commit: 'HEAD', dir: 'gate' }), ['gate/a.test.mjs', 'gate/c_test.py']);
  assert.deepEqual(deviceEprReaders({ root, commit: 'HEAD', dir: 'gate', named: new Set(['gate/c_test.py']) }), ['gate/c_test.py']);
  assert.deepEqual(deviceEprReaders({ root, commit: 'HEAD', dir: 'nothing' }), []);
  assert.throws(() => deviceEprReaders({ root, commit: 'no-such-rev', dir: 'gate' }), /device-epr reader scan failed/);
});

