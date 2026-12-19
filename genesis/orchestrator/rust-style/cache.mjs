// The job can offer bytes, never authorize them. A separate validator publishes
// successful builds to the read-only store and signs the exact manifest bytes.
import { createHash, createPublicKey, verify } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { lstatSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const names = ['epr-rust-style', 'epr-rust-style-checks', 'epr-rust-style-v2'];
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
const read = (file, limit = 128 << 20) => {
  const stat = lstatSync(file);
  if (!stat.isFile() || stat.size > limit || !stat.size) throw Error('invalid cache file');
  return readFileSync(file);
};

// The mounted environment digest identifies the immutable builder image and
// tool installation. Refuse mutable overrides outside the inventoried tree.
export function closure(root, environment, env = process.env, run = execFileSync) {
  if (!/^sha256:[0-9a-f]{64}$/.test(environment)) throw Error('unknown builder');
  // Loading arbitrary code into the verifier or the tests invalidates the
  // builder identity. Do not consume a caller-provided shadow binary.
  for (const name of Object.keys(env)) {
    if (/^(NODE_OPTIONS|NODE_PATH|LD_PRELOAD|LD_LIBRARY_PATH|GIT_CONFIG.*|RUST_STYLE_SHADOW_BIN|BASH_ENV|ENV)$/.test(name) && env[name]) {
      throw Error('unsupported builder override');
    }
  }
  const files = [];
  function walk(path) {
    const stat = lstatSync(join(root, path));
    if (stat.isDirectory()) {
      for (const child of readdirSync(join(root, path)).sort()) walk(join(path, child));
    } else if (stat.isFile()) {
      files.push([path, stat.mode, digest(readFileSync(join(root, path)))]);
    } else throw Error('unresolved checker input');
  }
  const dir = 'genesis/orchestrator';
  for (const path of ['rust-style', 'rust-style-ci.sh', 'rust-style-build-env.sh',
    'gate-steps.sh', 'cargo-lint.mjs']) walk(join(dir, path));
  walk('.cargo/config.toml');
  const configs = ['rustfmt.toml', '.rustfmt.toml', 'clippy.toml', '.clippy.toml',
    'rust-toolchain', 'rust-toolchain.toml', '.cargo/config', '.cargo/config.toml'];
  function optional(path) {
    const stat = lstatSync(path, { throwIfNoEntry: false });
    if (stat) {
      // Repository inputs move with the checkout. External configuration stays path-bound.
      const id = path.startsWith(root + '/') ? path.slice(root.length + 1) : path;
      files.push([id, digest(read(path))]);
    }
  }
  for (let at = join(root, dir); ; at = dirname(at)) {
    for (const config of configs) optional(join(at, config));
    if (dirname(at) === at) break;
  }
  for (const file of ['config', 'config.toml']) optional(join(env.CARGO_HOME || join(env.HOME, '.cargo'), file));
  optional('/var/lib/dpkg/status');
  const tools = [['rustc', '-vV'], ['cargo', '-Vv'], ['cargo', 'clippy', '-V'],
    ['rustfmt', '-V'], ['node', '-v'], ['cc', '--version'], ['ld', '--version'], ['git', '--version']]
    .map(([cmd, ...args]) => run(cmd, args, { cwd: root, encoding: 'utf8', timeout: 5000 }));
  const flags = Object.keys(env).sort()
    .filter(k => /^(CARGO|RUST|CC|CXX|AR|LD|CFLAGS|CPPFLAGS|LDFLAGS|CLIPPY|PATH|LANG|LC_|SOURCE_DATE_EPOCH|LIBRARY_PATH|CPATH|PKG_CONFIG|HOST|TARGET|PROTOC|MAKEFLAGS|GIT_|NODE_|BINDGEN|CPLUS_INCLUDE_PATH|C_INCLUDE_PATH|COMPILER_PATH)/.test(k))
    .filter(k => !/TOKEN|PASSWORD|SECRET/.test(k))
    // These labels describe the job or the scan range, never the compiler.
    .filter(k => !/^(GIT_(COMMIT|PREVIOUS_COMMIT|PREVIOUS_SUCCESSFUL_COMMIT|BRANCH|LOCAL_BRANCH|URL)|NODE_NAME|NODE_LABELS|HOSTNAME)$/.test(k))
    .map(k => [k, k === 'CARGO_TARGET_DIR' && env[k] === join(root, '.rust-style-target')
      ? './.rust-style-target' : env[k]]);
  return digest(JSON.stringify({ environment, files, tools, flags, arch: process.arch }));
}

export function offer(key, source, destination) {
  mkdirSync(destination, { mode: 0o700 });
  const binaries = {};
  for (const name of names) {
    const bytes = read(join(source, name));
    binaries[name] = digest(bytes);
    writeFileSync(join(destination, name), bytes, { flag: 'wx', mode: 0o500 });
  }
  writeFileSync(join(destination, 'manifest.json'), JSON.stringify({
    type: 'rust-style-validated-v1', key, binaries,
  }), { flag: 'wx' });
}

export function restore(key, publicKey, store, destination) {
  const source = join(store, key);
  const manifest = read(join(source, 'manifest.json'), 4096);
  const signer = createPublicKey(publicKey);
  if (signer.asymmetricKeyType !== 'ed25519' ||
      !verify(null, manifest, signer, read(join(source, 'manifest.sig'), 128))) throw Error('untrusted producer');
  const record = JSON.parse(manifest);
  if (record.type !== 'rust-style-validated-v1' || record.key !== key) throw Error('wrong checker closure');
  for (const name of names) {
    const bytes = read(join(source, name));
    if (digest(bytes) !== record.binaries[name]) throw Error('damaged executable');
    // Run only the bytes just checked, never a mutable path in the cache.
    writeFileSync(join(destination, name), bytes, { flag: 'wx', mode: 0o500 });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    const [action, destination, expected] = process.argv.slice(2);
    const policy = '/etc/elohim/rust-style';
    const key = closure(process.cwd(), read(join(policy, 'environment')).toString().trim());
    if (action === 'restore') {
      restore(key, read(join(policy, 'validator.pem')), join(process.env.CARGO_TARGET_DIR, 'validated'), destination);
    } else if (action === 'offer' && expected === key) {
      offer(key, join(process.env.CARGO_TARGET_DIR, 'debug'), destination);
    } else if (action !== 'key') throw Error('inputs changed');
    console.log(key);
  } catch (error) {
    console.error('rust-style cache unavailable:', error.code || error.message);
    process.exitCode = 1;
  }
}
