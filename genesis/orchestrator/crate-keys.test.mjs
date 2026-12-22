import { describe, test } from 'node:test';
import { strict as assert } from 'node:assert';
import { crateAttestations, crateKeys, EPRFS_RECIPE_STEP_COVERAGE } from './crate-keys.mjs';

function metadata(order = ['leaf', 'mid', 'top', 'unrelated']) {
  const deps = { leaf: [], mid: ['leaf'], top: ['mid'], unrelated: [] };
  return {
    packages: order.map(name => ({ id: name, name, manifest_path: `/repo/ws/${name}/Cargo.toml` })),
    workspace_members: [...order],
    resolve: {
      nodes: order.map(name => ({
        id: name,
        features: name === 'mid' ? ['zeta', 'alpha'] : [],
        deps: deps[name].map(pkg => ({ pkg, dep_kinds: [{ kind: null, target: null }] })),
      })),
    },
  };
}

function keys(overrides = {}) {
  const trees = { leaf: 'leaf-a', mid: 'mid-a', top: 'top-a', unrelated: 'unrelated-a', ...overrides.trees };
  return crateKeys({
    metadata: overrides.metadata || metadata(),
    treeOf: dir => trees[dir.split('/').at(-1)],
    toolchain: overrides.toolchain || 'rustc fixture\nhost: fixture',
    lockDigest: overrides.lockDigest || 'lock-a',
    outsideReadsDigest: 'reads-a',
    workspaceConfigDigest: overrides.workspaceConfigDigest || 'workspace-config-a',
    recipeDigest: overrides.recipeDigest || 'recipe-a',
    cargoEnv: { RUSTFLAGS: '', CARGO_BUILD_JOBS: '6' },
    step: overrides.step || 'eprfs:test',
  });
}

describe('per-crate verdict keys', () => {
  test('the eprfs recipe coverage attributes only workspace-wide steps', () => {
    assert.deepEqual(EPRFS_RECIPE_STEP_COVERAGE, {
      fmt: 'workspace', precheck: null, lint: 'workspace', bins: null, ark: null, test: 'workspace',
    });
    assert.equal(EPRFS_RECIPE_STEP_COVERAGE.unknown, undefined);
  });

  test('changing a leaf moves it and its reverse dependencies, but not an unrelated crate', () => {
    const before = keys();
    const after = keys({ trees: { leaf: 'leaf-b' } });
    for (const name of ['leaf', 'mid', 'top']) assert.notEqual(after[name], before[name], name);
    assert.equal(after.unrelated, before.unrelated);
  });

  test('changing a top crate moves only the top crate', () => {
    const before = keys();
    const after = keys({ trees: { top: 'top-b' } });
    assert.notEqual(after.top, before.top);
    for (const name of ['leaf', 'mid', 'unrelated']) assert.equal(after[name], before[name], name);
  });

  test('lock, toolchain and step changes each move every crate', () => {
    const before = keys();
    for (const after of [
      keys({ lockDigest: 'lock-b' }),
      keys({ toolchain: 'rustc other' }),
      keys({ step: 'eprfs:lint' }),
    ]) {
      for (const name of Object.keys(before)) assert.notEqual(after[name], before[name], name);
    }
  });

  function devMetadata() {
    // `serve` dev-depends on itself (a Cargo-legal self cycle, like eprfs-serve's `testing`
    // feature) and `peer` reaches `serve` only as a dev-dependency.
    const dev = [{ kind: 'dev', target: null }];
    const normal = [{ kind: null, target: null }];
    return {
      packages: ['serve', 'peer', 'leaf'].map(name => ({ id: name, name, manifest_path: `/repo/ws/${name}/Cargo.toml` })),
      workspace_members: ['serve', 'peer', 'leaf'],
      resolve: {
        nodes: [
          { id: 'serve', features: [], deps: [{ pkg: 'serve', dep_kinds: dev }, { pkg: 'leaf', dep_kinds: normal }] },
          { id: 'peer', features: [], deps: [{ pkg: 'serve', dep_kinds: dev }] },
          { id: 'leaf', features: [], deps: [] },
        ],
      },
    };
  }

  function devKeys(trees) {
    return crateKeys({
      metadata: devMetadata(),
      treeOf: dir => ({ serve: 'serve-a', peer: 'peer-a', leaf: 'leaf-a', ...trees })[dir.split('/').at(-1)],
      toolchain: 'rustc fixture', lockDigest: 'lock-a', outsideReadsDigest: 'reads-a',
      workspaceConfigDigest: 'workspace-config-a', recipeDigest: 'recipe-a',
      cargoEnv: {}, step: 'eprfs:test',
    });
  }

  test('a self dev-dependency keys without a cycle', () => {
    const before = devKeys({});
    assert.deepEqual(Object.keys(before).sort(), ['leaf', 'peer', 'serve']);
    assert.deepEqual(devKeys({}), before, 'stable');
  });

  test('a crate reached only as a dev-dependency still moves the crate that tests with it', () => {
    const before = devKeys({});
    const afterServe = devKeys({ serve: 'serve-b' });
    assert.notEqual(afterServe.serve, before.serve);
    assert.notEqual(afterServe.peer, before.peer, 'peer tests compile serve');
    assert.equal(afterServe.leaf, before.leaf);
    const afterLeaf = devKeys({ leaf: 'leaf-b' });
    assert.notEqual(afterLeaf.peer, before.peer, 'through serve\'s normal dependency on leaf');
  });

  test('keys are stable across runs and independent of member order', () => {
    const before = keys();
    assert.deepEqual(keys(), before);
    const reversed = ['unrelated', 'top', 'mid', 'leaf'];
    const shuffled = metadata(reversed);
    shuffled.resolve.nodes.reverse();
    for (const node of shuffled.resolve.nodes) node.deps.reverse();
    assert.deepEqual(keys({ metadata: shuffled }), before);
  });

  function nonMemberMetadata({ features = [], path = false } = {}) {
    const normal = [{ kind: null, target: null }];
    return {
      packages: [
        ...['left', 'right', 'other'].map(name => ({
          id: name, name, manifest_path: `/repo/ws/${name}/Cargo.toml`,
        })),
        {
          id: 'shared@1', name: 'shared',
          manifest_path: path ? '/repo/vendor/shared/Cargo.toml' : '/registry/shared/Cargo.toml',
          source: path ? null : 'registry+https://example.invalid/index',
        },
      ],
      workspace_members: ['left', 'right', 'other'],
      resolve: { nodes: [
        { id: 'left', features: [], deps: [{ pkg: 'shared@1', dep_kinds: normal }] },
        { id: 'right', features: [], deps: [{ pkg: 'shared@1', dep_kinds: normal }] },
        { id: 'other', features: [], deps: [] },
        { id: 'shared@1', features, deps: [] },
      ] },
    };
  }

  function nonMemberKeys({ features = [], path = false, vendorTree = 'vendor-a' } = {}) {
    return crateKeys({
      metadata: nonMemberMetadata({ features, path }),
      treeOf: dir => ({ left: 'left-a', right: 'right-a', other: 'other-a', shared: vendorTree })[
        dir.split('/').at(-1)
      ],
      toolchain: 'rustc fixture', lockDigest: 'lock-a', outsideReadsDigest: 'reads-a',
      workspaceConfigDigest: 'workspace-config-a', recipeDigest: 'recipe-a',
      cargoEnv: {}, step: 'eprfs:test',
    });
  }

  test('external feature unification moves every member reaching the package', () => {
    const before = nonMemberKeys();
    const after = nonMemberKeys({ features: ['test-util'] });
    for (const name of ['left', 'right']) assert.notEqual(after[name], before[name], name);
    assert.equal(after.other, before.other);
  });

  test('a non-member path dependency tree moves every member reaching it', () => {
    const before = nonMemberKeys({ path: true });
    const after = nonMemberKeys({ path: true, vendorTree: 'vendor-b' });
    for (const name of ['left', 'right']) assert.notEqual(after[name], before[name], name);
    assert.equal(after.other, before.other);
  });

  test('workspace configuration digest moves every step key', () => {
    const before = keys();
    const after = keys({ workspaceConfigDigest: 'workspace-config-b' });
    for (const name of Object.keys(before)) assert.notEqual(after[name], before[name], name);
  });

  test('recipe command digest moves every step key', () => {
    const before = keys();
    const after = keys({ recipeDigest: 'recipe-b' });
    for (const name of Object.keys(before)) assert.notEqual(after[name], before[name], name);
  });
});

test('crate attestations require full green coverage and bind all three phase keys', () => {
  const make = trees => ['fmt','lint','test'].flatMap(phase => {
    const parent = 'eprfs:' + phase;
    return Object.entries(keys({ step: parent, trees })).map(([name,key]) =>
      ({ parent, step: parent + ':' + name, status: 'green', synthesized: false, outcome: 'ran', key }));
  });
  const rows = make();
  const first = crateAttestations(rows, metadata());
  assert.equal(first.length, 4);
  const next = crateAttestations(make({ mid: 'mid-b' }), metadata());
  assert.deepEqual(first.filter((r,i) => r.key !== next[i].key).map(r => r.name),
    ['eprfs-crate-shadow-mid','eprfs-crate-shadow-top']);
  for (const bad of [rows.slice(1), [...rows.slice(1), rows[1]], [{ ...rows[0], status: 'red' }, ...rows.slice(1)],
    [{ ...rows[0], synthesized: true }, ...rows.slice(1)]]) assert.deepEqual(crateAttestations(bad, metadata()), []);
});

test('path dependency identity survives a change of checkout', () => {
  function at(root) {
    const data = metadata();
    data.workspace_root = root + '/ws';
    const id = 'path+file://' + root + '/dep#1';
    data.packages.push({ id, name: 'dep', version: '1', source: null, manifest_path: root + '/dep/Cargo.toml' });
    data.resolve.nodes.push({ id, deps: [] });
    data.resolve.nodes[0].deps.push({ pkg: id });
    return keys({ metadata: data, trees: { dep: 'same-tree' } });
  }
  assert.deepEqual(at('/station-one'), at('/station-two'));
});

test('a member reached only through a path package outside the workspace moves the crate that reaches it', () => {
  const data = metadata(['leaf', 'top', 'unrelated']);
  const node = id => data.resolve.nodes.find(row => row.id === id);
  data.packages.push({ id: 'outer', name: 'outer', version: '1', source: null, manifest_path: '/repo/outer/Cargo.toml' });
  const normal = [{ kind: null, target: null }];
  node('top').deps = [{ pkg: 'outer', dep_kinds: normal }];
  // Its dev-dependency is not built for `top`.
  data.resolve.nodes.push({ id: 'outer', deps: [{ pkg: 'leaf', dep_kinds: normal },
    { pkg: 'unrelated', dep_kinds: [{ kind: 'dev', target: null }] }] });
  const at = trees => keys({ metadata: data, trees: { outer: 'outer-a', ...trees } });
  const moved = trees => { const [a, b] = [at({}), at(trees)]; return Object.keys(a).filter(name => a[name] !== b[name]); };
  assert.deepEqual(moved({ leaf: 'leaf-b' }), ['leaf', 'top']);
  assert.deepEqual(moved({ unrelated: 'unrelated-b' }), ['unrelated']);
});
