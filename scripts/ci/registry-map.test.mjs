// Hermetic tests for scripts/ci/registry-map.mjs: a small repository with one of each kind of file.
// The hosts are ours because first-party is decided by host; names and digests are invented and
// nothing is fetched.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test, { after } from 'node:test';
import { fileURLToPath } from 'node:url';
import { expand, isLeftOut, literals, parseImage, pinOf, readMap, stagesOf, supplierOfUrl } from './registry-map.mjs';

const script = fileURLToPath(new URL('./registry-map.mjs', import.meta.url));
const A = 'a'.repeat(64), B = 'b'.repeat(64), C = 'c'.repeat(64);
const COMMIT = '0123456789abcdef0123456789abcdef01234567', PIN = '89abcdef0123456789abcdef0123456789abcdef';
const CRATES = 'registry+https://github.com/rust-lang/crates.io-index';
const NEXUS = 'https://nexus.ethosengine.com/repository';
const crate = (name, version, source, checksum) =>
  ['[[package]]', `name = "${name}"`, `version = "${version}"`, ...(source ? [`source = "${source}"`] : []), ...(checksum ? [`checksum = "${checksum}"`] : []), ''].join('\n');

const TREE = {
  'one/Cargo.lock': `version = 4\n\n${crate('mine', '0.1.0')}\n${crate('twice', '1.0.0', CRATES, A)}\n${crate('from-git', '0.2.0', `git+https://github.com/someone/thing?rev=0123456#${COMMIT}`)}`,
  'two/Cargo.lock': `version = 4\n\n${crate('twice', '1.0.0', `sparse+${NEXUS}/cargo-internal/`, B)}\n${crate('twice-again', '1.0.0', CRATES, C)}`,
  'broken/Cargo.lock': '<<<<<<< ours\nversion = 4\n',
  'pnpm-lock.yaml': [
    "lockfileVersion: '9.0'", '', 'importers:', '', '  .:', '    dependencies: {}', '', 'packages:', '',
    "  '@elohim/ours@1.2.3':", '    resolution: {integrity: sha512-b3Vycw==}', '',
    '  left@2.0.0:', '    resolution: {integrity: sha512-bGVmdA==}', '',
    '  maybe@3.0.0:', '    resolution: {integrity: sha512-bWF5YmU=}', '    os: [darwin]', '',
    'snapshots:', '', "  '@elohim/ours@1.2.3': {}", '', '  left@2.0.0(maybe@3.0.0): {}', '', '  maybe@3.0.0:', '    optional: true', '',
  ].join('\n'),
  '.npmrc': `registry=https://registry.npmjs.org/\n@elohim:registry=${NEXUS}/npm-hosted/\n`,
  '.cargo/config.toml': `[registries.elohim]\nindex = "sparse+${NEXUS}/cargo-internal/"\n[source.crates-io]\nreplace-with = "elohim"\n`,
  'yarn.lock': '# not read\n',
  'flake.lock': JSON.stringify({ nodes: { root: { inputs: {} }, nixpkgs: { locked: { type: 'github', owner: 'NixOS', repo: 'nixpkgs', rev: PIN, narHash: 'sha256-bmFy' } } } }, null, 2),
  'flake.nix': '{\n  inputs.nixpkgs.url = "github:NixOS/nixpkgs";\n  nixConfig.extra-substituters = [ "https://some.cachix.org" ];\n}\n',
  'open/flake.nix': '{ inputs.tools.url = "github:someone/tools/release-1"; }\n',
  '.gitmodules': '[submodule "sub"]\n\tpath = sub\n\turl = https://github.com/ethosengine/sub.git\n',
  'rust-toolchain.toml': '[toolchain]\nchannel = "1.90.0"\n',
  '.nvmrc': '24.1.0\n',
  'package.json': JSON.stringify({ name: 'root', packageManager: 'pnpm@10.1.0', devDependencies: { left: '2' }, scripts: { browsers: 'playwright install chromium' } }, null, 2),
  'stray/package.json': JSON.stringify({ name: 'stray', dependencies: { left: '2' } }),
  'image/Dockerfile': [
    '# syntax=docker/dockerfile:1', 'ARG BASE=harbor.ethosengine.com/ethosengine/base:latest', 'ARG WORKER',
    `FROM rust:1.90.0-slim@sha256:${A} AS builder`, 'RUN apt-get update && apt-get install -y \\', '    # why curl', '    curl jq=1.7 \\', '  && cargo install tool --version 2.3.4 --locked',
    'FROM ${BASE}', 'FROM ${WORKER}', 'FROM node:24', 'COPY --from=builder /x /x', 'RUN npm install --production', '',
  ].join('\n'),
  'Jenkinsfile': [
    '// image: commented.example.net/no:1', 'pipeline {', "  agent { kubernetes { yaml '''", '    image: harbor.ethosengine.com/ethosengine/ci-builder:latest', "'''", '  } }', '  stages {',
    "    stage('Unit Tests') {", '      sh """', '        curl -sL https://github.com/acme/tool/releases/download/v1.0.0/tool.tgz -o t.tgz || true',
    '        oras pull harbor.ethosengine.com/ethosengine/thing:${VERSION}', '      """', '    }',
    "    stage('Fetch') {", '      copyArtifacts(', "        projectName: 'other-job',", '        selector: lastSuccessful(),', '        optional: true)', '    }', '  }', '}', '',
  ].join('\n'),
  'scripts/get.sh': [
    '#!/bin/bash', 'TOOL_VERSION=3.2.1', `BASE="\${BASE:-${NEXUS}/github-releases-proxy/acme}"`,
    '# a comment', 'curl -fsSL "$BASE/tool/releases/download/v$TOOL_VERSION/tool" -o tool',
    '', '', '', '', '', '', '', '', '', '',
    'fetch() { curl -fsSLo "$1" "$3" && echo "$2  $1" | sha256sum -c -; }',
    `fetch tool.tgz ${B} \\`, '  https://registry.npmjs.org/yaml/-/yaml-2.8.3.tgz', 'curl -o "$out" "$SOMEWHERE/file"', 'curl -s http://localhost:8090/health',
    'echo "run: cargo install printed-only"', 'cat <<EOF', '  cargo install also-printed', 'EOF', 'nerdctl pull "$IMAGE"', 'pip install demo==1.2.3 loose', 'npx something', '',
  ].join('\n'),
  'scripts/fetch.sh': [
    '#!/bin/bash', `npm pack @elohim/ours --registry=${NEXUS}/npm/`, 'npm view "@elohim/ours@$V" --registry=https://registry.npmjs.org/ version', 'pnpm add one-more @some/other@2.0.0',
    'pnpm install --frozen-lockfile || pnpm install', 'corepack enable', 'gh release download "$TAG" --pattern "a.js" --dir out', 'gh release download v7 -R acme/tool -p b.js',
    'nix-env -iA nixpkgs.gh', 'git submodule update --init --depth 1 -- sub gone', 'fetch_url "https://fonts.googleapis.com/css2?family=Noto,wght@0"',
    'fetch_url https://fonts.gstatic.com/s/icons/v145/abc.woff2', 'curl -sf https://harbor.ethosengine.com/v2/ethosengine/site/manifests/latest', 'LABEL=https://harbor.ethosengine.com/v2', '',
  ].join('\n'),
  'scripts/image.sh': [
    '#!/bin/bash', 'REGISTRY="harbor.ethosengine.com/ethosengine"', 'PIN="${REGISTRY}/engine:conductor-$(git rev-parse HEAD:sub | cut -c1-12)"', 'echo "e.g. OTHER_IMAGE=${REGISTRY}/example:1.0.0 $0"',
    'args+=(--build-arg "SOURCE_IMAGE=${PIN}")', 'docker build --build-arg "OTHER_IMAGE=$OTHER_IMAGE" -f image/Dockerfile .', `base=\${WORKER:-harbor.ethosengine.com/tools/base@sha256:${C}}`,
    'pinned=$(resolve "$REGISTRY/storage:${STORAGE_TAG:?STORAGE_TAG is required}")', 'nerdctl push "$REGISTRY/published:$TAG"', '"${ORAS}" manifest fetch "$REGISTRY/bundle:${1:?usage: image.sh <tag>}"', 'nerdctl create "$1" true', '',
  ].join('\n'),
  'data/inputs.json': JSON.stringify({ storage: `harbor.ethosengine.com/ethosengine/stored@sha256:${B}`, other: 'image' }, null, 2),
  'data/plain.json': '{"image": "picture.png"}\n',
  'loose/Cargo.toml': '[package]\nname = "loose"\n[dependencies]\nserde = "1"\nplug = { git = "https://github.com/someone/plug", branch = "main" }\n[dependencies.long]\nversion = "2"\n',
  'one/Cargo.toml': '[package]\nname = "mine"\n[dependencies]\ntwice = "1"\n',
  'elsewhere/Cargo.toml': '[package]\nname = "mine"\n[dependencies]\ntwice = "1"\n',
  'other.Jenkinsfile': [
    '// bash scripts/get.sh is only spoken of', "url: 'https://github.com/ethosengine/whole.git',", 'checkout scm', "sh 'rm -f package.json && bash \"$WORKSPACE/scripts/image.sh\"'",
    "sh 'nix develop \"path:$WORKSPACE/open\" --command true'", "sh 'echo Jenkinsfile'", '',
  ].join('\n'),
  'genesis/docs/old/copy.sh': 'cargo install from-a-document\n',
  'bin/tool': '#!/usr/bin/env bash\ngit clone --depth 1 -b main https://github.com/someone/cloned.git\n',
  'justfile': 'setup:\n    corepack prepare pnpm@latest --activate\n',
  'devfile.yaml': 'components:\n  - container:\n      image: quay.io/someone/dev:v1.2.3\n',
  'deploy/app.yaml': 'spec:\n  - image: harbor.ethosengine.com/ethosengine/site:SITE_TAG_PLACEHOLDER\n  - image: nginx:alpine\n',
  'deploy/plain.yaml': 'kind: ConfigMap\n',
  'pkg/build-manifest.json': JSON.stringify({ pipeline: 'demo', jenkinsPath: 'Jenkinsfile', steps: { compile: { inputs: { sources: ['one/**', 'image/*'], buildProcess: ['Jenkinsfile'] } } } }),
  'x/tests/fixtures/Cargo.lock': `version = 4\n\n${crate('invented', '9.9.9', CRATES, C)}`,
};

const root = mkdtempSync(join(tmpdir(), 'registry-map-'));
after(() => rmSync(root, { recursive: true, force: true }));
// A hook exports GIT_DIR for the checkout it runs in; the small repository must not become that one.
const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')));
const git = (...args) => execFileSync('git', ['-C', root, ...args], { env, encoding: 'utf8', stdio: 'pipe' });
for (const [path, text] of Object.entries(TREE)) {
  mkdirSync(dirname(join(root, path)), { recursive: true });
  writeFileSync(join(root, path), text, path === 'bin/tool' ? { mode: 0o755 } : {});
}
git('init', '-q');
git('add', '-A');
git('update-index', '--chmod=+x', 'bin/tool');
git('update-index', '--add', '--cacheinfo', `160000,${PIN},sub`);
mkdirSync(join(root, 'sub'));
writeFileSync(join(root, 'untracked.sh'), 'cargo install never-tracked\n');

const map = readMap(root);
const rows = name => map.rows.filter(r => r.name === name);
const row = name => { const found = rows(name); assert.equal(found.length, 1, `${name}: ${found.length} rows`); return found[0]; };
const unread = (file, reason) => map.notRead.some(n => n.file === file && reason.test(n.reason));

test('one crate with two sources is two rows, each with its own supplier and digest', () => {
  const found = rows('twice');
  assert.deepEqual(found.map(r => [r.supplier, r.digest, r.firstParty]), [['Nexus cargo', `sha256:${B}`, true], ['crates.io', `sha256:${A}`, false]]);
  assert.equal(found[1].pin, 'digest');
  assert.deepEqual(found[1].files.map(f => [f.path, f.lines]), [['one/Cargo.lock', [7]]]);
  assert.equal(row('from-git').digest, `git-commit:${COMMIT}`);
  assert.equal(rows('mine').length, 0, 'a crate in the tree is not taken from outside');
  assert.equal(map.counts.inTreeCrates, 1);
});

test('npm rows take their supplier from .npmrc and their need from the lockfile', () => {
  assert.equal(row('left').supplier, 'npmjs');
  assert.equal(row('left').digest, 'sha512:bGVmdA==');
  assert.equal(row('left').files[0].required, 'required');
  assert.equal(row('maybe').files[0].required, 'optional');
  const locked = rows('@elohim/ours').find(r => r.pin === 'digest');
  assert.deepEqual([locked.supplier, locked.firstParty], ['Nexus npm', true]);
});

test('a digest, a version and a moving tag are told apart', () => {
  assert.deepEqual([row('rust').pin, row('rust').digest, row('rust').version], ['digest', `sha256:${A}`, '1.90.0-slim']);
  assert.equal(row('quay.io/someone/dev').pin, 'version');
  assert.deepEqual(rows('node').map(r => [r.kind, r.pin]), [['image', 'moving'], ['download', 'version']]);
  for (const tag of ['latest', 'dev-latest', '1.0.3-dev-latest', 'alpine', '24', '1.91-bookworm', 'main']) assert.equal(pinOf(tag), 'moving', tag);
  for (const tag of ['1.2.3', 'v1.1.0', '1.90.0-slim', `engine-${COMMIT.slice(0, 12)}`, 'nightly-2026-01-02', COMMIT]) assert.equal(pinOf(tag), 'version', tag);
  for (const tag of ['$TAG', 'SITE_TAG_PLACEHOLDER', '{{ tag }}']) assert.equal(pinOf(tag), 'unresolved', tag);
  assert.equal(pinOf(null), 'none');
});

test('a Dockerfile gives its images, packages and tools; its own stages are not images', () => {
  assert.equal(row('docker/dockerfile').pin, 'moving');
  const base = row('harbor.ethosengine.com/ethosengine/base');
  assert.deepEqual([base.supplier, base.pin, base.files[0].fromVariable, base.files[0].scope], ['Harbor', 'moving', true, 'build']);
  assert.equal(rows('builder').length, 0);
  assert.equal(row('curl').pin, 'none');
  assert.deepEqual([row('jq').version, row('jq').pin], ['1.7', 'version']);
  assert.deepEqual([row('tool').supplier, row('tool').version], ['crates.io', '2.3.4']);
});

test('a Jenkinsfile gives the stage, the steps it selects, and what the call says is optional', () => {
  const release = row('acme/tool:tool.tgz');
  assert.deepEqual([release.supplier, release.version, release.pin], ['GitHub releases', 'v1.0.0', 'version']);
  assert.deepEqual([release.files[0].stage, release.files[0].scope, release.files[0].required], ['Unit Tests', 'test', 'optional']);
  assert.deepEqual([release.selectedBy, release.namedFrom], [['demo/compile'], ['Jenkinsfile']]);
  const job = row('other-job');
  assert.deepEqual([job.supplier, job.pin, job.files[0].stage, job.files[0].required], ['Jenkins artifacts', 'moving', 'Fetch', 'optional']);
  const builder = row('harbor.ethosengine.com/ethosengine/ci-builder');
  assert.deepEqual([builder.firstParty, builder.files[0].stage, builder.files[0].scope], [true, 'unknown', 'unknown']);
  assert.equal(map.rows.some(r => r.name.startsWith('commented')), false);
});

test('a script gives its downloads with the checksum beside them; printed text is not a download', () => {
  const proxied = row('acme/tool:tool');
  assert.deepEqual([proxied.supplier, proxied.version, proxied.files[0].fromVariable], ['Nexus github-releases-proxy', 'v3.2.1', true]);
  assert.deepEqual([row('yaml').kind, row('yaml').version, row('yaml').digest], ['npm', '2.8.3', `sha256:${B}`]);
  assert.deepEqual([row('demo').supplier, row('demo').pin, row('loose').pin], ['PyPI', 'version', 'none']);
  for (const name of ['printed-only', 'also-printed', 'never-tracked']) assert.equal(rows(name).length, 0, name);
  assert.equal(map.counts.npx, 1);
  assert.deepEqual([row('github.com/someone/cloned').version, row('github.com/someone/cloned').pin], ['main', 'moving'], 'a script without an extension is read');
});

test('packages and releases taken outside a lockfile keep the registry the command names', () => {
  const ours = rows('@elohim/ours').filter(r => r.pin !== 'digest');
  assert.deepEqual(ours.map(r => [r.supplier, r.kind, r.pin]).sort(), [['Nexus npm', 'npm', 'moving'], ['npmjs', 'lookup', 'unresolved']]);
  assert.deepEqual([row('one-more').pin, row('@some/other').pin], ['moving', 'version']);
  assert.deepEqual([row('ethosengine/elohim:a.js').pin, row('ethosengine/elohim:a.js').firstParty], ['unresolved', true]);
  assert.deepEqual([row('acme/tool:b.js').supplier, row('acme/tool:b.js').version, row('acme/tool:b.js').pin], ['GitHub releases', 'v7', 'version']);
  assert.deepEqual([row('nixpkgs.gh').supplier, row('nixpkgs.gh').pin], ['Nix caches', 'moving']);
  assert.equal(row('fonts.googleapis.com/css2').pin, 'none');
  assert.deepEqual([row('fonts.gstatic.com/s/icons/v145/abc.woff2').version, row('fonts.gstatic.com/s/icons/v145/abc.woff2').pin], ['v145', 'version']);
  for (const reason of [/without --frozen-lockfile/, /corepack enable/, /release tag/, /no submodule here/, /names no file/]) assert.ok(unread('scripts/fetch.sh', reason), String(reason));
  assert.equal(map.notRead.filter(n => /names no file/.test(n.reason)).length, 1, 'an address in a value is not a request');
  assert.equal(map.notRead.filter(n => /without --frozen-lockfile/.test(n.reason)).length, 1);
});

test('an image is found in a build argument, a default value and a JSON file, and a published one is not', () => {
  const name = short => `harbor.ethosengine.com/ethosengine/${short}`;
  assert.deepEqual([row(name('engine')).version, row(name('engine')).pin], [`conductor-${PIN.slice(0, 12)}`, 'version'], 'the tag comes from the submodule commit');
  assert.equal(row('harbor.ethosengine.com/tools/base').digest, `sha256:${C}`);
  assert.deepEqual([row(name('stored')).pin, row(name('stored')).files[0].lines], ['digest', [2]]);
  assert.equal(map.filesRead['JSON with image digests'], 1);
  assert.deepEqual([row(name('bundle')).kind, row(name('bundle')).version, row(name('bundle')).pin], ['lookup', '${1}', 'unresolved']);
  const loose = map.notRead.filter(n => /outside a pull/.test(n.reason));
  assert.deepEqual(loose.map(n => [n.file, n.what, n.supplier]), [['scripts/image.sh', name('storage:${STORAGE_TAG}'), 'Harbor']]);
  assert.equal(map.notRead.filter(n => n.file === 'scripts/image.sh' && /image name built from a variable/.test(n.reason)).length, 2);
  assert.equal([...map.rows, ...map.notRead].some(x => /published|example/.test(x.name ?? x.what)), false);
});

test('a crate without a lockfile is listed and its git sources have rows', () => {
  assert.deepEqual([row('github.com/someone/plug').supplier, row('github.com/someone/plug').version, row('github.com/someone/plug').pin], ['GitHub git', 'main', 'moving']);
  const open = map.notRead.filter(n => /without a tracked Cargo\.lock/.test(n.reason));
  assert.deepEqual(open.map(n => [n.file, n.what]), [['elsewhere/Cargo.toml', 'mine: 1 dependencies'], ['loose/Cargo.toml', 'loose: 3 dependencies']], 'a lock covers a namesake only below it');
});

test('namedFrom follows scripts from a Jenkinsfile, not comments, other Jenkinsfiles or bare manifests', () => {
  assert.deepEqual(row('harbor.ethosengine.com/ethosengine/engine').namedFrom, ['other.Jenkinsfile']);
  assert.deepEqual(row('rust').namedFrom, ['other.Jenkinsfile'], 'through the script that names the Dockerfile');
  assert.deepEqual(row('github.com/someone/tools').namedFrom, ['other.Jenkinsfile'], 'a flake is entered by its directory');
  for (const name of ['demo', 'acme/tool:tool', 'left']) assert.deepEqual(row(name).namedFrom, [], name);
  assert.deepEqual(rows('pnpm').find(r => r.version === '10.1.0').namedFrom, []);
  assert.deepEqual(row('other-job').namedFrom, ['Jenkinsfile']);
  assert.equal(row('github.com/ethosengine/whole').pin, 'unresolved');
  assert.equal(map.notRead.filter(n => n.file === 'other.Jenkinsfile' && /source checkout/.test(n.reason)).length, 2);
});

test('flakes, submodules, toolchains and browsers', () => {
  const nixpkgs = row('github.com/NixOS/nixpkgs');
  assert.deepEqual([nixpkgs.kind, nixpkgs.digest, nixpkgs.pin], ['flake', 'nar-sha256:bmFy', 'digest'], 'the lock speaks for its flake.nix');
  assert.equal(row('github.com/someone/tools').pin, 'moving', 'a flake without a lock');
  assert.deepEqual(row('github.com/ethosengine/sub').files.map(f => f.path), ['.gitmodules', 'scripts/fetch.sh'], 'the command that fetches it is a use');
  assert.deepEqual([row('github.com/ethosengine/sub').digest, row('github.com/ethosengine/sub').firstParty], [`git-commit:${PIN}`, true]);
  assert.deepEqual([row('rust toolchain').version, row('rust toolchain').pin], ['1.90.0', 'version']);
  assert.deepEqual(rows('pnpm').map(r => r.pin), ['version', 'moving']);
  assert.equal(row('chromium').supplier, 'Browser downloads (playwright)');
  assert.deepEqual(map.registries.map(r => r.supplier).sort(), ['Nexus cargo', 'Nexus npm', 'Nix caches', 'npmjs']);
});

test('what cannot be resolved is listed, never dropped', () => {
  assert.ok(unread('sub', /not checked out/));
  assert.ok(unread('broken/Cargo.lock', /not a lockfile/));
  assert.ok(unread('yarn.lock', /no parser/));
  assert.ok(unread('image/Dockerfile', /image name built from a variable/));
  assert.ok(unread('image/Dockerfile', /npm install outside/));
  assert.ok(unread('scripts/get.sh', /image name built from a variable/));
  assert.ok(unread('scripts/get.sh', /download address built from a variable/));
  assert.ok(unread('Jenkinsfile', /image version built from a variable/));
  assert.ok(unread('deploy/app.yaml', /image version built from a variable/));
  assert.ok(unread('.cargo/config.toml', /source replacement/));
  assert.ok(unread('stray/package.json', /no tracked lockfile/));
  assert.equal(row('harbor.ethosengine.com/ethosengine/site').pin, 'unresolved', 'the supplier is known, so it also has a row');
});

/** A repository of its own from `{path: text}`, read once; `change` may spoil it after the files are tracked. */
function readTree(tree, change = () => {}, gitlink = null) {
  const at = mkdtempSync(join(tmpdir(), 'registry-map-'));
  const run = (...args) => execFileSync('git', ['-C', at, ...args], { env, stdio: 'pipe' });
  try {
    for (const [path, text] of Object.entries(tree)) { mkdirSync(dirname(join(at, path)), { recursive: true }); writeFileSync(join(at, path), text); }
    run('init', '-q');
    run('add', '-A');
    if (gitlink) run('update-index', '--add', '--cacheinfo', `160000,${PIN},${gitlink}`);
    change(at, run);
    return readMap(at);
  } finally { rmSync(at, { recursive: true, force: true }); }
}

// One line per rule: what a file says; its rows as `supplier | name | version | pin`; why the rest is not read.
const DL = 'https://dl.acme.net', REL = 'https://github.com/a/b/releases/download';
const GET = 'get() { obtain "$1" x; echo "$2  x" | sha256sum -c; }\n'; // checks what it takes
const CASES = [
  // lockfiles and manifests: nothing is a digest that the file does not give
  ['Cargo.lock', `version = 4\n${crate('bare', '1.0.0', CRATES)}`, ['crates.io | bare | 1.0.0 | version']],
  ['Cargo.lock', `version = 4\n${crate('afloat', '1.0.0', 'git+https://github.com/a/afloat?branch=x')}`, ['GitHub git | afloat | 1.0.0 | moving']],
  ['Cargo.lock', `version = 4\n${crate('odd', '1.0.0', 'ftp:x')}`, [], ['unknown kind of source']],
  ['Cargo.lock', 'version = 4\n[[package]]\nname = "half"\n', [], ['without a name or version']],
  ['rust-toolchain.toml', '[toolchain]\ncomponents = []\n', [], ['no channel']],
  ['pnpm-lock.yaml', `lockfileVersion: '9.0'\r\npackages:\r\n  tar@1.0.0:\r\n    resolution: {tarball: ${DL}/tar.tgz}\r\n  bad@1.0.0:\r\n    os: [x]\r\n`, ['dl.acme.net | tar | 1.0.0 | version'], ['no resolution']],
  ['pnpm-lock.yaml', "lockfileVersion: '6.0'\npackages:\n", [], ['lockfile version 6.0']],
  ['pnpm-lock.yaml', "lockfileVersion: '9.0'\n", [], ['no package found']],
  ['flake.lock', '{"nodes":{"n":{"locked":{"type":"github","owner":"a","repo":"b"}},"p":{"locked":{"type":"path"}},"z":null}}', ['GitHub git | github.com/a/b | - | moving'], ['locked input of type path']],
  ['flake.nix', '{ a.url = "github:a/b/$REV"; b.url = "gitlab:a/c"; }\n', ['GitHub git | github.com/a/b | $REV | unresolved'], ['does not read', 'version built from a variable']],
  ['package.json', `{"packageManager":"pnpm@10.1.0+sha512.${A}"}`, ['Node and corepack | pnpm | 10.1.0 | digest']],
  ['package.json', '{"packageManager":"pnpm"}', [], ['packageManager']],
  ['Cargo.toml', `[package]\nname = "c"\n[dependencies]\na = { git = "https://github.com/a/r", rev = "${COMMIT}" }\nb = { git = "https://github.com/a/s", rev = "main" }\nd = { git = "https://github.com/a/t", tag = "v1.0.0" }\n[patch.crates-io]\ne = { git = "https://github.com/a/u" }\n`,
    [`GitHub git | github.com/a/r | ${COMMIT} | digest`, 'GitHub git | github.com/a/s | main | moving', 'GitHub git | github.com/a/t | v1.0.0 | version', 'GitHub git | github.com/a/u | - | moving'], ['without a tracked Cargo.lock']],
  ['.node-version', '24\n', ['Node and corepack | node | 24 | moving']],
  ['build-manifest.json', '{"steps":{"a":null}}', []],
  ['Makefile', 'x:\n', [], ['no parser']],
  // versions that move
  ['s.sh', 'docker pull quay.io/a/b', ['quay.io | quay.io/a/b | - | moving']],
  ['s.sh', 'docker pull quay.io/a/b@sha256:12', ['quay.io | quay.io/a/b | - | unresolved'], ['not a whole image digest']],
  ['s.sh', 'cargo install x --version ^1.2.3', ['crates.io | x | ^1.2.3 | moving']],
  ['s.sh', 'apt-get -o A=b install -y -t backports jq=$V x=1.* y=1.2 a/b', ['Distribution packages (apt) | jq | $V | unresolved', 'Distribution packages (apt) | x | 1.* | moving', 'Distribution packages (apt) | y | 1.2 | version'], ['does not read', 'version built from a variable']],
  ['s.sh', `curl -LO ${REL}/nightly-x86_64/x.tgz`, ['GitHub releases | a/b:x.tgz | nightly-x86_64 | moving']],
  ['s.sh', `curl -LO ${REL}/build-x86_64/x.tgz`, ['GitHub releases | a/b:x.tgz | build-x86_64 | moving']],
  ['s.sh', `curl -LO ${REL}/latest-v2/x.tgz`, ['GitHub releases | a/b:x.tgz | latest-v2 | moving']],
  ['s.sh', 'curl -LO https://github.com/a/b/releases/latest/download/x-1.2.3.tgz', ['GitHub releases | a/b:x-1.2.3.tgz | latest | moving']],
  ['s.sh', `curl -LO ${REL}/$V/x.tgz`, ['GitHub releases | a/b:x.tgz | $V | unresolved'], ['part of the address']],
  ['s.sh', 'git clone -b $B https://github.com/a/b', ['GitHub git | github.com/a/b | $B | unresolved'], ['version built from a variable']],
  ['s.sh', 'gh release download nightly -R a/b -p x\ngh release download -R a/b -p y', ['GitHub releases | a/b:y | - | moving', 'GitHub releases | a/b:x | nightly | moving']],
  ['s.sh', 'T=1.0.0; for T in 2.0.0 3.0.0; do docker pull quay.io/a/c:$T; done', ['quay.io | quay.io/a/c | $T | unresolved'], ['image version']],
  ['s.sh', 'V=1.2.3\nread -r V < f\ndocker pull quay.io/a/c:$V', ['quay.io | quay.io/a/c | $V | unresolved'], ['image version']],
  ['s.sh', 'V=1.0.0\nV+=-x\ndocker pull quay.io/a/c:${V:-2.0.0}', ['quay.io | quay.io/a/c | ${V:-2.0.0} | unresolved'], ['image version']],
  // a checksum belongs to the file it is checked on
  ['s.sh', `H=${A}\ncurl -o /t/x.tgz ${DL}/x-1.2.3.tgz\necho "$H  x.tgz" | sha256sum -c -`, ['dl.acme.net | dl.acme.net/x-1.2.3.tgz | 1.2.3 | digest']],
  ['Dockerfile', `RUN curl -LO ${DL}/a.tgz && curl -LO ${DL}/b.tgz && echo "${A}  a.tgz" | sha256sum -c`, ['dl.acme.net | dl.acme.net/a.tgz | - | digest', 'dl.acme.net | dl.acme.net/b.tgz | - | none']],
  ['s.sh', `HASH=${A}\ncurl -o tool "$MIRROR/tool.bin"; echo "$HASH tool" | sha256sum -c\ncurl -LO ${DL}/other/latest/other.tgz`, ['dl.acme.net | dl.acme.net/other/latest/other.tgz | - | none'], ['download address']],
  ['s.sh', `curl -o t ${DL}/a.tgz\ncurl -o t ${DL}/b.tgz\necho "${A}  t" | sha256sum -c`, ['dl.acme.net | dl.acme.net/a.tgz | - | none', 'dl.acme.net | dl.acme.net/b.tgz | - | digest']],
  ['s.sh', `curl -o t ${DL}/a.tgz\necho "${A}  t" | sha256sum`, ['dl.acme.net | dl.acme.net/a.tgz | - | none']],
  ['s.sh', `curl -o t ${DL}/a.tgz\necho "${A}  t" | sha256sum -c || true`, ['dl.acme.net | dl.acme.net/a.tgz | - | none']],
  ['s.sh', `wget -qO t ${DL}/a.tgz\necho "${A}  t" | sha256sum -c`, ['dl.acme.net | dl.acme.net/a.tgz | - | digest']],
  ['s.sh', `curl ${DL}/a.tgz | tar xz\necho "${A}  a.tgz" | sha256sum -c`, ['dl.acme.net | dl.acme.net/a.tgz | - | none']],
  ['s.sh', `wget -qO- ${DL}/a.tgz | tar xz\necho "${A}  a.tgz" | sha256sum -c`, ['dl.acme.net | dl.acme.net/a.tgz | - | none']],
  ['s.sh', `curl ${DL}/a.tgz > t\necho "${A}  t" | sha256sum -c`, ['dl.acme.net | dl.acme.net/a.tgz | - | digest']],
  ['s.sh', `curl -H "x: ${A}" -LO ${DL}/a.tgz\nsha256sum a.tgz`, ['dl.acme.net | dl.acme.net/a.tgz | - | none']],
  ['s.sh', `${GET}log_it a.tgz ${A} ${DL}/a.tgz`, ['dl.acme.net | dl.acme.net/a.tgz | - | none']],
  ['s.sh', `${GET}get ${A} ${DL}/a.tgz ${DL}/b.tgz`, ['dl.acme.net | dl.acme.net/a.tgz | - | none', 'dl.acme.net | dl.acme.net/b.tgz | - | none']],
  ['s.sh', `${GET}get ${A} ${B} ${DL}/a.tgz`, ['dl.acme.net | dl.acme.net/a.tgz | - | none']],
  ['s.sh', `${GET}get ${DL}/${A}/a.tgz`, [`dl.acme.net | dl.acme.net/${A}/a.tgz | - | none`]],
  ['Dockerfile', `ADD --checksum=sha256:${A} ${DL}/a /a\nADD ${DL}/v1.2.3/tool /t\nADD https://github.com/a/b.git#v1 /b`, ['dl.acme.net | dl.acme.net/a | - | digest', 'dl.acme.net | dl.acme.net/v1.2.3/tool | 1.2.3 | version'], ['names no file']],
  // one hash is not shared between the addresses of one command, and a check that is ignored checks nothing
  ...['curl -LO @/a.tgz -LO @/b.tgz', 'curl -L -o a.tgz @/a.tgz -o b @/b.tgz', 'wget @/a.tgz @/b.tgz'].map(c => ['s.sh', `${c.replaceAll('@', DL)}\necho "${A}  a.tgz" | sha256sum -c`, ['dl.acme.net | dl.acme.net/a.tgz | - | none', 'dl.acme.net | dl.acme.net/b.tgz | - | none']]),
  ['s.sh', `curl -o a.tgz "$U" -o b ${DL}/b.tgz\necho "${A}  a.tgz" | sha256sum -c`, ['dl.acme.net | dl.acme.net/b.tgz | - | none']],
  ...[['C || echo "checksum error; exit"', 0], ['C && echo ok || echo bad', 0], ['if ! C; then echo warn; fi\nexit 1', 0], ['if C; then echo ok; fi\ntar xf t', 0], ['C || return 0', 0],
    ['C >/dev/null 2>&1 || { echo "bad"; exit 1; }', 1], ['C || {\n  echo bad\n  exit 1\n}', 1], ['if ! C; then\n  exit 1\nfi', 1], ['if C; then\n  mv t u\nfi', 1]]
    .flatMap(([how, good]) => [
      ['s.sh', `curl -o t ${DL}/a.tgz\n${how.replace('C', () => `echo "${A}  t" | sha256sum -c -`)}`, [`dl.acme.net | dl.acme.net/a.tgz | - | ${good ? 'digest' : 'none'}`]],
      ['s.sh', `get() {\n  obtain "$1" t\n  ${how.replace('C', () => 'echo "$2  t" | sha256sum -c -').replaceAll('\n', '\n  ')}\n}\nget x ${A} ${DL}/a.tgz`, [`dl.acme.net | dl.acme.net/a.tgz | - | ${good ? 'digest' : 'none'}`]],
    ]),
  ['s.sh', `get() {\n  # echo "$2  x" | sha256sum -c\n  obtain "$1" x\n}\nget ${A} ${DL}/a.tgz`, ['dl.acme.net | dl.acme.net/a.tgz | - | none']],
  ['s.sh', `URL=${DL}/x-1.2.3.tgz\ncurl -Lo t "$URL"\necho "${A}  t" | sha256sum -c -`, ['dl.acme.net | dl.acme.net/x-1.2.3.tgz | 1.2.3 | digest']],
  ['s.sh', `URL=${DL}/x-1.2.3.tgz\ncurl -Lo t "$URL"\necho "${A}  t" | sha256sum -c -\ncurl -Lo u "$URL"`, ['digest', 'version'].map(pin => `dl.acme.net | dl.acme.net/x-1.2.3.tgz | 1.2.3 | ${pin}`)],
  // suppliers
  ['s.sh', 'curl -LO https://nodejs.org/dist/v24.1.0/n.tar.gz', ['Node and corepack | nodejs.org/dist/v24.1.0/n.tar.gz | 24.1.0 | version']],
  ['s.sh', 'curl -LO https://files.pythonhosted.org/p/x-1.0.0.whl', ['PyPI | files.pythonhosted.org/p/x-1.0.0.whl | 1.0.0 | version']],
  ['s.sh', 'curl -LO https://jenkins.ethosengine.com/job/a/job/dev/lastSuccessfulBuild/artifact/o/x', ['Jenkins artifacts | a/dev:o/x | lastSuccessfulBuild | moving']],
  ['s.sh', 'curl -LO https://jenkins.acme.net/job/a/3/artifact/x', ['jenkins.acme.net | a:x | 3 | moving']],
  ['s.sh', 'curl -LO https://raw.githubusercontent.com/a/b/main/x', ['GitHub raw files | raw.githubusercontent.com/a/b/main/x | main | moving']],
  ['s.sh', 'curl -o x https://files.acme.net:$PORT/x.tgz', ['files.acme.net | files.acme.net:$PORT/x.tgz | - | none'], ['part of the address']],
  ['s.sh', 'curl -LO https://user:$TOKEN@github.com/a/b/releases/download/v1/x.tgz', ['GitHub releases | a/b:x.tgz | v1 | version']],
  ['s.sh', 'curl -LO https://$HOST/x.tgz\nget https://$HOST/y.tgz\ncurl "$U" | bash\ncurl -s "$U"\ncurl -o /dev/null "$U"', [], ['download address', 'download address', 'download address']],
  ['s.sh', `curl -o a "$U"; curl -LO ${DL}/b.tgz`, ['dl.acme.net | dl.acme.net/b.tgz | - | none'], ['download address']],
  ['s.sh', 'git clone git@github.com:a/b.git\ngit clone https://${TOKEN}@github.com/a/c.git\ngit clone ../d', ['GitHub git | github.com/a/b | - | moving', 'GitHub git | github.com/a/c | - | moving'], ['or a path']],
  ['s.sh', 'curl -LO https://bob:TOKEN@ss@h.acme.net/x.tgz', ['h.acme.net | h.acme.net/x.tgz | - | none']],
  ['s.sh', 'curl -o x https://dl.$D/x.tgz\ncurl https://dl.${D}/i.sh | bash\nwget https://$H.acme.net/y.tgz\nwget --spider https://$H/z', [], Array(3).fill('download address')],
  // printed, or run
  ['s.sh', 'fail=0 cargo install a5\nfail cargo install no', ['crates.io | a5 | - | moving']],
  ['s.sh', 'T=1.0.0\necho -n "version? "; read T\ndocker pull quay.io/a/c:$T', ['quay.io | quay.io/a/c | $T | unresolved'], ['image version']],
  ['s.sh', 'T=1.0.0\necho "e.g. T=2.0.0; T=3.0.0"\necho "more\ndocker pull quay.io/a/c:$T', ['quay.io | quay.io/a/c | 1.0.0 | version']],
  ['s.sh', 'T=1.0.0\necho start; T=2.0.0\ndocker pull quay.io/a/c:$T', ['quay.io | quay.io/a/c | $T | unresolved'], ['image version']],
  ['s.sh', 'echo "downloading"; cargo install a1 && echo "it\'s here" && cargo install a2\necho "$(cargo install a3)" > x\necho "cargo install a4" | bash\necho "cargo install no; cargo install no"', ['a1', 'a2', 'a3', 'a4'].map(n => `crates.io | ${n} | - | moving`)],
  ['s.sh', 'cat <<EOF | kubectl apply -f -\n  image: quay.io/a/b:v1.0.0\nEOF\ncat <<NEVER\ncargo install kept', ['crates.io | kept | - | moving', 'quay.io | quay.io/a/b | v1.0.0 | version']],
  // commands
  ['s.sh', 'cargo install one two@2.0.0\ncargo install --registry elohim ours\ncargo install --path x', ['crates.io | one | - | moving', 'crates.io | two | 2.0.0 | version'], ['cargo install source']],
  ['s.sh', 'cargo install foo --version 1.2.3 # needed by lint\ncargo --locked install b1\ncargo +nightly --locked install b2\ncargo install 1/x\npip --quiet install p1==1.0.0 # why\npip --index-url https://n/ install p2', ['crates.io | b1 | - | moving', 'crates.io | b2 | - | moving', 'crates.io | foo | 1.2.3 | version', 'PyPI | p1 | 1.0.0 | version'], ['does not read', 'package index']],
  ['Jenkinsfile', `sh(script: "cargo install foo", returnStdout: true)\nsh 'cargo install baz' // comment here\nsh(script: 'npm install -g bar@1.2.3', label: 'x')\nsh "npm install -g \\"q@1.0.0\\" 'r'"\n`,
    ['crates.io | baz | - | moving', 'crates.io | foo | - | moving', 'npmjs | bar | 1.2.3 | version', 'npmjs | q | 1.0.0 | version', 'npmjs | r | - | moving']],
  ['s.sh', `npm --registry ${NEXUS}/npm/ install -g foo@1.0.0\nnpm -g install bar`, ['Nexus npm | foo | 1.0.0 | version', 'npmjs | bar | - | moving']],
  ['s.sh', 'npm --prefix d install -g foo@^1.2.3 github:a/b\nnpm install -g x --registry "$NEXUS"\nnpm ci', ['npmjs | foo | ^1.2.3 | moving'], ['does not read', 'registry built from a variable', 'npm install outside']],
  ['s.sh', 'pnpm --filter z add y\npnpm dlx w@1.0.0 arg\npnpm install --frozen-lockfile=false\npnpm install --frozen-lockfile', ['npmjs | w | 1.0.0 | version', 'npmjs | y | - | moving'], ['without --frozen-lockfile']],
  ['s.sh', "pip install 'a>=1.0.0' 'b[x]==1.2.*' c==$V\npip install -r r.txt git+https://github.com/a/b.git\npip install -i https://n/ d", ['PyPI | a | >=1.0.0 | moving', 'PyPI | b | 1.2.* | moving', 'PyPI | c | $V | unresolved'], ['version built from a variable', 'requirements file', 'does not read', 'package index']],
  ['s.sh', 'yarn install\nyarn add x\nbun add q\nuv tool install u\npipx install black\ngo get x\ngh run download 1', [], Array(7).fill('no rule for')],
  ['s.sh', 'docker pull --platform linux/amd64 node:24\ndocker run --rm -e "A=b c" alpine sh\ndocker run --unheard of quay.io/a/b:1', ['Docker Hub | alpine | - | moving', 'Docker Hub | node | 24 | moving'], ['image name not found', 'outside a pull']],
  ['s.sh', 'oras pull -o ./out quay.io/e/x:1.0.0\ncrane pull --unheard of z', ['quay.io | quay.io/e/x | 1.0.0 | version'], ['artifact name not found']],
  ['Dockerfile', 'FROM scratch\nRUN --mount=type=bind,from=quay.io/a/one:v1.0.0 --mount=type=bind,from=quay.io/a/two:v1.0.0 x\nCOPY --from=nginx:1.2.3 /a /b\nCOPY --from=0 /a /b', ['Docker Hub | nginx | 1.2.3 | version', 'quay.io | quay.io/a/one | v1.0.0 | version', 'quay.io | quay.io/a/two | v1.0.0 | version']],
  ['app.dockerfile', 'FROM node:24\n', ['Docker Hub | node | 24 | moving']],
  ['s.sh', 'apk add --no-cache -X r tini\ndnf install -y make', ['Distribution packages (apk) | tini | - | none', 'Distribution packages (rpm) | make | - | none']],
  ['s.sh', 'rustup toolchain install nightly-2026-01-01 -c rustfmt\nrustup target add wasm\nrustup default stable\nrustup update\nrustup target add $T', ['rust component rustfmt | - | none', 'rust target wasm | - | none', 'rust toolchain | nightly-2026-01-01 | version', 'rust toolchain | stable | moving'].map(x => `static.rust-lang.org | ${x}`), ['rustup without a name', 'Rust component or toolchain']],
  ['s.sh', 'go install github.com/a/tool@v1.0.0\ngo install ./x github.com/a/next', ['GitHub git | github.com/a/next | - | moving', 'GitHub git | github.com/a/tool | v1.0.0 | version']],
  ['s.sh', `nix develop github:a/b/${COMMIT}\nnix run nixpkgs#jq\nnix build gitlab:a/b\nnix-env -i jq`, [`GitHub git | github.com/a/b | ${COMMIT} | digest`, 'GitHub git | nixpkgs#jq | - | moving'], ['does not read', 'does not read']],
  ['s.sh', 'cypress install\nplaywright install', ['Browser downloads (cypress) | default browsers | - | none', 'Browser downloads (playwright) | default browsers | - | none']],
  ['s.sh', 'corepack prepare --activate\ncorepack enable\ngit submodule update', ['Node and corepack | the packageManager of the working directory | - | unresolved'], ['corepack enable', 'corepack without', 'without a path']],
  ['hook', '#!/bin/sh\ncargo install h\n', ['crates.io | h | - | moving']],
  ['.github/workflows/w.yml', `jobs:\n  image: node:24\n  a:\n    - uses: a/b@v3\n    - uses: a/c@${COMMIT}\n    - uses: ./own\n`, ['Docker Hub | node | 24 | moving', 'GitHub git | github.com/a/b | v3 | moving', `GitHub git | github.com/a/c | ${COMMIT} | digest`]],
  ['Jenkinsfile', "git url: 'https://github.com/a/b', branch: 'x'\n", ['GitHub git | github.com/a/b | - | unresolved'], ['source checkout']],
  ['Jenkinsfile', "copyArtifacts(projectName: \"${JOB}\", selector: specific('3'))\n", ['Jenkins artifacts | ${JOB} | specific | unresolved'], ['job name or build number']],
];
test('one line per rule: the supplier, the version and the pin, or the reason it is not read', () => {
  const place = ([name], i) => (name.startsWith('.github') ? name.replace('w.yml', `${i}.yml`) : `c${i}/${name}`);
  const found = readTree(Object.fromEntries(CASES.map((c, i) => [place(c, i), c[1]])));
  CASES.forEach((c, i) => {
    const mine = found.rows.filter(r => r.files.some(f => f.path === place(c, i)));
    assert.deepEqual(mine.map(r => `${r.supplier} | ${r.name} | ${r.version ?? '-'} | ${r.pin}`).sort(), [...c[2]].sort(), c[1]);
    for (const r of mine) assert.equal(r.pin === 'digest', r.digest !== null, `${r.name}: a digest, and no digest without one`);
    const open = found.notRead.filter(n => n.file === place(c, i)).map(n => n.reason), why = [...c[3] ?? []];
    assert.equal(open.length, why.length, `${c[1]}\n${open.join('\n')}`);
    for (const reason of open) {
      const at = why.findIndex(w => reason.includes(w));
      assert.ok(at >= 0, `${c[1]}\n${reason}`);
      why.splice(at, 1);
    }
  });
  assert.doesNotMatch(JSON.stringify(found), /TOKEN/, 'a login in an address is not printed');
});

test('a tracked file that is missing or not valid is listed, and the rest is still read', () => {
  const found = readTree({ 'flake.lock': '{', 'Cargo.lock': 'version = 4\n', '.nvmrc': '24.1.0\n' }, at => rmSync(join(at, 'Cargo.lock')));
  assert.deepEqual(found.notRead.map(n => n.file).sort(), ['Cargo.lock', 'flake.lock']);
  assert.equal(found.rows.length, 1);
});

test('nothing outside the root is read through a link, and a tracked link is not read twice', () => {
  const outside = mkdtempSync(join(tmpdir(), 'registry-map-out-'));
  try {
    writeFileSync(join(outside, '.nvmrc'), '9.9.9\n');
    const found = readTree({ '.nvmrc': '1.0.0\n', 'sub/.nvmrc': '1.0.0\n', 'own/.nvmrc': '3.0.0\n' }, (at, run) => {
      symlinkSync('../own/.nvmrc', join(at, 'own', '.node-version'));
      symlinkSync(join(outside, '.nvmrc'), join(at, '.node-version'));
      run('add', '-A');
      rmSync(join(at, '.nvmrc'));
      rmSync(join(at, 'sub'), { recursive: true });
      symlinkSync(join(outside, '.nvmrc'), join(at, '.nvmrc'));
      symlinkSync(outside, join(at, 'sub'));
    });
    assert.deepEqual(found.rows.map(r => [r.version, r.files.map(f => f.path)]), [['3.0.0', ['own/.nvmrc']]]);
    assert.deepEqual(found.notRead.map(n => n.file).sort(), ['.node-version', '.nvmrc', 'sub/.nvmrc']);
  } finally { rmSync(outside, { recursive: true, force: true }); }
});

test('a submodule that cannot be read, stands at another commit or has no address is listed', () => {
  const broken = readTree({ '.nvmrc': '1.0.0\n' }, at => { mkdirSync(join(at, 'm')); writeFileSync(join(at, 'm/.git'), 'gitdir: /nope\n'); }, 'm');
  assert.deepEqual(broken.notRead.map(n => [n.file, n.reason.split(':')[0]]), [['m', 'not readable'], ['m', 'no .gitmodules entry names where it comes from']]);
  assert.equal(broken.rows.length, 1);
  const moved = readTree({ '.gitmodules': '[submodule "m"]\n\tpath = m\n\turl = git@github.com:ethosengine/m.git\n' }, at => {
    const inner = (...args) => execFileSync('git', ['-C', join(at, 'm'), '-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'core.hooksPath=/dev/null', '-c', 'commit.gpgsign=false', ...args], { env, stdio: 'pipe' });
    mkdirSync(join(at, 'm'));
    writeFileSync(join(at, 'm/.nvmrc'), '2.0.0\n');
    inner('init', '-q');
    inner('add', '-A');
    inner('commit', '-qm', 'x');
  }, 'm');
  assert.match(moved.notRead[0].reason, /checked out at another commit/);
  assert.equal(moved.notRead.length, 1);
  assert.deepEqual(moved.rows.map(r => [r.supplier, r.name, r.firstParty]), [['GitHub git', 'github.com/ethosengine/m', true], ['Node and corepack', 'node', false]]);
});

test('a nested .npmrc is listed and not applied; a lock covers only the crates it holds', () => {
  const found = readTree({
    'd/.npmrc': 'registry=https://npm.acme.net/\n', 's.sh': 'npm install -g x\n',
    'Cargo.lock': `version = 4\n${crate('held', '0.1.0')}`, 'held/Cargo.toml': '[package]\nname = "held"\n[dependencies]\na = "1"\n',
    'out/Cargo.toml': '[package]\nname = "out"\n[dependencies]\na = "1"\n', 'ws/Cargo.toml': '[workspace.dependencies]\na = { git = "https://github.com/a/w" }\n',
  });
  assert.deepEqual(found.rows.map(r => [r.supplier, r.name]), [['GitHub git', 'github.com/a/w'], ['npmjs', 'x']]);
  assert.deepEqual(found.notRead.map(n => n.file).sort(), ['d/.npmrc', 'out/Cargo.toml', 'ws/Cargo.toml']);
});

test('a login in a registry address is not printed', () => {
  const at = 'https://bob:s3c@ret@nexus.ethosengine.com/repository';
  const found = readTree({
    '.npmrc': `registry=${at}/npm/\n`, '.cargo/config.toml': `[registries.x]\nindex = "sparse+${at}/cargo-internal/"\n`, 'flake.nix': `{ nixConfig.substituters = [ "${at}/nix" ]; }\n`,
    'flake.lock': JSON.stringify({ nodes: { a: { locked: { type: 'tarball', url: `${at}/a.tgz` } } } }),
  });
  assert.deepEqual(found.registries.map(r => r.url), ['npm/', 'cargo-internal/', 'nix'].map(x => `${NEXUS}/${x}`));
  assert.deepEqual(found.registries.map(r => r.supplier), ['Nexus npm', 'Nexus cargo', 'Nexus nix']);
  assert.doesNotMatch(JSON.stringify(found), /bob|s3c|ret@/);
});

test('two crates of one name under a lock that holds it once are both listed', () => {
  const toml = '[package]\nname = "cli"\n[dependencies]\nserde = "1"\n', lock = `version = 4\n${crate('cli', '0.1.0')}`;
  const unlocked = tree => readTree(tree).notRead.map(n => [n.file, n.reason.split(':')[0]]);
  const two = { 'Cargo.lock': lock, 'crates/cli/Cargo.toml': toml, 'tools/cli/Cargo.toml': toml };
  assert.deepEqual(unlocked(two), ['crates', 'tools'].map(d => [`${d}/cli/Cargo.toml`, 'the lock above holds fewer crates of this name than there are']));
  assert.deepEqual(unlocked({ ...two, 'tools/cli/Cargo.lock': lock }), [], 'its own lock tells them apart');
});

test('test inputs and documents are left out by name and listed', () => {
  assert.deepEqual(map.excluded, ['genesis/docs/old/copy.sh', 'x/tests/fixtures/Cargo.lock']);
  assert.equal(rows('from-a-document').length, 0);
  assert.equal(rows('invented').length, 0);
  assert.ok(isLeftOut('a/__tests__/b.sh') && isLeftOut('scripts/x.test.sh'));
  assert.ok(!isLeftOut('elohim/holochain/tests/sweettest/Cargo.lock'), 'a test crate still takes its crates from outside');
});

test('files read are counted per kind', () => {
  assert.equal(map.filesRead['Cargo.lock'], 3);
  assert.equal(map.filesRead['shell script'], 4);
  assert.equal(map.filesRead['YAML with images'], 1);
});

test('helpers', () => {
  assert.equal(supplierOfUrl('https://static.rust-lang.org/dist/x'), 'static.rust-lang.org');
  assert.equal(supplierOfUrl('https://somewhere.example.net/x'), 'somewhere.example.net');
  assert.equal(parseImage('localhost:5000/a/b').tag, null);
  assert.equal(parseImage('ghcr.io/a/b:v1.0.0').supplier, 'ghcr.io');
  const vars = literals(['A=1', 'B=x', 'B=y', 'C=$(date)', 'def d = "two"', 'e = env.OTHER']);
  assert.deepEqual([...vars], [['A', '1'], ['B', null], ['C', null], ['d', 'two'], ['e', null]], 'two values, or a computed one, say nothing');
  assert.equal(expand('${A}-$B-${C:-z}-${D:-z}', vars), '1-$B-${C:-z}-z', 'a fallback counts only where the file sets nothing');
  assert.deepEqual(stagesOf(["  stage('One') {", '    x {', '    }', '  }', 'y']), [{ name: 'One', from: 1, to: 4 }]);
});

test('the command prints the same reading, writes nothing, and refuses an unknown option', () => {
  const before = readdirSync(root).sort();
  const run = (...args) => spawnSync(process.execPath, [script, '--root', root, ...args], { encoding: 'utf8', env, maxBuffer: 1 << 26 });
  // As in a hook, with variables that name another checkout.
  const json = spawnSync(process.execPath, [script, '--root', root, '--json'], { encoding: 'utf8', env: { ...env, GIT_DIR: join(root, 'nowhere') }, maxBuffer: 1 << 26 });
  assert.equal(json.status, 0, json.stderr);
  assert.equal(JSON.parse(json.stdout).rows.length, map.rows.length);
  const text = run();
  assert.match(text.stdout, /conductor-89abcdef0123 \[version\].* <- other\.Jenkinsfile\n/);
  assert.match(text.stdout, /It does not say that anything is available or recoverable\./);
  assert.match(text.stdout, new RegExp(`Not read: ${map.notRead.length}\\n`));
  assert.match(text.stdout, /Files read: .*Cargo\.lock 3/);
  assert.equal(run('--nope').status, 2);
  assert.deepEqual(readdirSync(root).sort(), before);
});
