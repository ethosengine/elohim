import { describe, it } from 'node:test';
import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { walkGraph, topoSort } from './graph-walker.mjs';
import { loadManifests, resolveStep } from './manifest-utils.mjs';

// ── Helpers ──────────────────────────────────────────────────────

function makeManifest(pipeline, steps, gate) {
  return {
    path: `${pipeline}/build-manifest.json`,
    content: {
      manifestVersion: '1.0',
      pipeline,
      description: `Test manifest for ${pipeline}`,
      steps,
      ...(gate ? { gate } : {}),
    },
  };
}

function makeStep(sources = [], depends = [], buildProcess = []) {
  return {
    description: 'test step',
    inputs: { sources, buildProcess },
    outputs: { artifacts: ['test-artifact'], verify: null },
    depends,
    executor: { stage: 'Test', function: null },
  };
}

// ── resolveStep ──────────────────────────────────────────────────

describe('resolveStep', () => {
  it('qualifies bare step names', () => {
    assert.equal(resolveStep('build-angular', 'elohim'), 'elohim:build-angular');
  });

  it('passes through already-qualified names', () => {
    assert.equal(resolveStep('elohim-sophia:build-sophia-umd', 'elohim'), 'elohim-sophia:build-sophia-umd');
  });
});

// ── Source glob matching ─────────────────────────────────────────

describe('source glob matching', () => {
  it('matches a file against a glob pattern', () => {
    const manifests = [
      makeManifest('app', {
        build: makeStep(['app/src/**']),
      }, { projects: { 'my-app': { dir: 'app' } } }),
    ];
    const result = walkGraph(manifests, ['app/src/main.ts']);
    assert.equal(result.projects.length, 1);
    assert.equal(result.projects[0].name, 'my-app');
    assert.ok(result.projects[0].reasons.some(r => r.startsWith('source:')));
  });

  it('does not match unrelated files', () => {
    const manifests = [
      makeManifest('app', {
        build: makeStep(['app/src/**']),
      }, { projects: { 'my-app': { dir: 'app' } } }),
    ];
    const result = walkGraph(manifests, ['other/file.txt']);
    assert.equal(result.projects.length, 0);
  });

  it('matches tsconfig glob patterns', () => {
    const manifests = [
      makeManifest('app', {
        build: makeStep(['app/tsconfig*.json']),
      }, { projects: { 'my-app': { dir: 'app' } } }),
    ];
    const result = walkGraph(manifests, ['app/tsconfig.app.json']);
    assert.equal(result.projects.length, 1);
  });

  // A governance file inside a source tree is not a source change: orchestrator
  // #1987 rebuilt and rolled the edge fleet for elohim/elohim-storage/src/.epr-meta.
  it('a .epr-meta file or directory under a source glob triggers nothing', () => {
    const manifests = [
      makeManifest('app', {
        build: makeStep(['app/src/**']),
      }, { projects: { 'my-app': { dir: 'app' } } }),
    ];
    assert.equal(walkGraph(manifests, ['app/src/.epr-meta']).projects.length, 0);
    assert.equal(walkGraph(manifests, ['app/src/.epr-meta/x.habit.md']).projects.length, 0);
    assert.equal(walkGraph(manifests, ['./app/src/.epr-meta']).projects.length, 0);
    assert.equal(walkGraph(manifests, ['app/src/.epr-meta', 'app/src/main.ts']).projects.length, 1);
  });

  it('the Groovy walker carries the same exclusion', () => {
    const groovy = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), 'build-graph.groovy'), 'utf8');
    assert.match(groovy, /def isGovernancePath\(String filePath\)/);
    assert.match(groovy, /split\('\/'\)\.any \{ it == '\.epr-meta' \}/);
    assert.match(groovy, /for \(def file : changedFiles\) \{\n\s+if \(isGovernancePath\(file\)\) continue\n/);
  });

  it('explicit local policy inputs select their gate without dispatching a pipeline', () => {
    const manifests = [makeManifest('app', {
      build: makeStep(['app/**']),
    }, { projects: {
      app: { dir: 'app', steps: ['build'] },
      policy: { dir: 'app', inputs: { sources: ['app/.epr-meta/**'] } },
    } })];
    const result = walkGraph(manifests, ['app/.epr-meta/objects/policy.json']);
    assert.deepEqual(result.projects.map(p => p.name), ['policy']);
    assert.deepEqual(result.pipelines, []);
  });
});

// ── BuildProcess file matching ───────────────────────────────────

describe('buildProcess matching', () => {
  it('matches whole-file references', () => {
    const manifests = [
      makeManifest('app', {
        build: makeStep([], [], ['Jenkinsfile']),
      }, { projects: { 'my-app': { dir: 'app' } } }),
    ];
    const result = walkGraph(manifests, ['Jenkinsfile']);
    assert.equal(result.projects.length, 1);
    assert.ok(result.projects[0].reasons.some(r => r.includes('buildProcess: Jenkinsfile')));
  });

  it('matches @function references by file', () => {
    const manifests = [
      makeManifest('app', {
        build: makeStep([], [], ['Jenkinsfile@buildAngularApp']),
      }, { projects: { 'my-app': { dir: 'app' } } }),
    ];
    const result = walkGraph(manifests, ['Jenkinsfile']);
    assert.equal(result.projects.length, 1);
    assert.ok(result.projects[0].reasons.some(r => r.includes('buildProcess: Jenkinsfile@buildAngularApp')));
  });

  it('does not match when referenced file is not changed', () => {
    const manifests = [
      makeManifest('app', {
        build: makeStep([], [], ['Jenkinsfile']),
      }, { projects: { 'my-app': { dir: 'app' } } }),
    ];
    const result = walkGraph(manifests, ['src/main.ts']);
    assert.equal(result.projects.length, 0);
  });
});

// ── No dependency propagation (source-only detection) ────────────

describe('no dependency propagation', () => {
  it('does NOT cascade staleness through cross-manifest dependencies', () => {
    const manifests = [
      makeManifest('lib', {
        build: makeStep(['lib/src/**']),
      }, { projects: { lib: { dir: 'lib' } } }),
      makeManifest('app', {
        build: makeStep([], ['lib:build']),
      }, { projects: { app: { dir: 'app' } } }),
    ];
    // Only lib sources changed — app should NOT be triggered
    const result = walkGraph(manifests, ['lib/src/index.ts']);
    assert.equal(result.projects.length, 1);
    assert.equal(result.projects[0].name, 'lib');
  });

  it('detects both projects when both have direct source matches', () => {
    const manifests = [
      makeManifest('lib', {
        build: makeStep(['lib/src/**']),
      }, { projects: { lib: { dir: 'lib' } } }),
      makeManifest('app', {
        build: makeStep(['app/src/**'], ['lib:build']),
      }, { projects: { app: { dir: 'app' } } }),
    ];
    // Both have source changes — both trigger independently
    const result = walkGraph(manifests, ['lib/src/index.ts', 'app/src/main.ts']);
    assert.equal(result.projects.length, 2);
  });

  it('gate fires when any watched step has direct source match', () => {
    const manifests = [
      makeManifest('app', {
        compile: makeStep(['app/src/**']),
        bundle: makeStep([], ['compile']),
      }, { projects: { app: { dir: 'app' } } }),
    ];
    // compile is directly stale, bundle is not — but gate watches both
    const result = walkGraph(manifests, ['app/src/main.ts']);
    assert.equal(result.projects.length, 1);
    assert.equal(result.projects[0].name, 'app');
  });
});

// ── Gate mapping ─────────────────────────────────────────────────

describe('gate mapping', () => {
  it('maps steps to specific gate projects via steps field', () => {
    const manifests = [
      makeManifest('edge', {
        'build-doorway': makeStep(['doorway/**']),
        'build-storage': makeStep(['storage/**']),
      }, {
        projects: {
          doorway: { dir: 'doorway/service', steps: ['build-doorway'] },
          storage: { dir: 'elohim/storage', steps: ['build-storage'] },
        },
      }),
    ];
    const result = walkGraph(manifests, ['doorway/src/main.rs']);
    assert.equal(result.projects.length, 1);
    assert.equal(result.projects[0].name, 'doorway');
    assert.equal(result.projects[0].dir, 'doorway/service');
  });

  it('triggers all gate projects when steps is omitted', () => {
    const manifests = [
      makeManifest('app', {
        build: makeStep(['app/**']),
      }, { projects: { 'my-app': { dir: 'app' } } }),
    ];
    const result = walkGraph(manifests, ['app/src/main.ts']);
    assert.equal(result.projects.length, 1);
    assert.equal(result.projects[0].name, 'my-app');
  });

  it('returns empty when no gate field exists', () => {
    const manifests = [
      makeManifest('app', { build: makeStep(['app/**']) }),
    ];
    const result = walkGraph(manifests, ['app/src/main.ts']);
    assert.equal(result.projects.length, 0);
  });

  it('returns empty when no manifests provided', () => {
    const result = walkGraph([], ['app/src/main.ts']);
    assert.equal(result.projects.length, 0);
  });
});

// ── Topological output ordering ──────────────────────────────────

describe('output ordering', () => {
  it('orders dependencies before dependents', () => {
    const manifests = [
      makeManifest('sophia', {
        build: makeStep(['sophia/**']),
      }, { projects: { sophia: { dir: 'sophia' } } }),
      makeManifest('app', {
        build: makeStep(['app/**'], ['sophia:build']),
      }, { projects: { app: { dir: 'app' } } }),
    ];
    const result = walkGraph(manifests, ['sophia/src/x.ts', 'app/src/y.ts']);
    assert.equal(result.projects.length, 2);
    assert.equal(result.projects[0].name, 'sophia');
    assert.equal(result.projects[1].name, 'app');
  });

  it('stable order for independent projects', () => {
    const manifests = [
      makeManifest('aaa', {
        build: makeStep(['aaa/**']),
      }, { projects: { aaa: { dir: 'aaa' } } }),
      makeManifest('bbb', {
        build: makeStep(['bbb/**']),
      }, { projects: { bbb: { dir: 'bbb' } } }),
    ];
    const result = walkGraph(manifests, ['aaa/x.ts', 'bbb/y.ts']);
    assert.equal(result.projects.length, 2);
  });
});

// ── CLI: .ci-ignore filter ───────────────────────────────────────
// The CLI is what .husky/pre-push pipes $CHANGED into. It must drop
// files listed in repo-root .ci-ignore (basenames like CLAUDE.md,
// subtrees like .claude/, .husky/, .github/) BEFORE matching against
// any manifest glob. A push that only touches CI-ignored paths must
// emit zero projects, matching the Jenkinsfile orchestrator's behavior.

describe('CLI .ci-ignore filtering', () => {
  const CLI = resolve(dirname(fileURLToPath(import.meta.url)), 'graph-walker.mjs');

  function runCli(stdinLines) {
    const out = execFileSync('node', [CLI], {
      input: stdinLines.join('\n'),
      encoding: 'utf8',
    });
    return JSON.parse(out);
  }

  it('emits zero projects when only .claude/ files change', () => {
    const result = runCli(['.claude/skills/foo/SKILL.md', '.claude/settings.json']);
    assert.equal(result.projects.length, 0);
  });

  it('emits zero projects when only CLAUDE.md / AGENTS.md change', () => {
    const result = runCli(['CLAUDE.md', 'app/elohim-app/AGENTS.md', 'sophia/CLAUDE.md']);
    assert.equal(result.projects.length, 0);
  });

  it('emits zero projects when only .husky/ files change', () => {
    const result = runCli(['.husky/pre-push']);
    assert.equal(result.projects.length, 0);
  });

  it('still detects real source changes mixed with ignored ones', () => {
    const result = runCli([
      'CLAUDE.md',                                   // ignored
      '.claude/skills/x.md',                          // ignored
      'app/elohim-app/src/app/app.component.ts',     // real source — should match a manifest
    ]);
    // We don't pin which project — just that the ignored files didn't
    // suppress the real one.
    assert.ok(result.projects.length >= 1,
      `expected at least one project for the real source change; got ${JSON.stringify(result.projects)}`);
  });
});

// ── projectsFromStale ────────────────────────────────────────────

import { projectsFromStale } from './graph-walker.mjs';

describe('projectsFromStale — an external oracle can supply the stale set', () => {
  it('maps stale steps to gate projects and keeps gate-only input matches', () => {
    const manifests = [
      makeManifest('comp', { ci: makeStep(['elohim/comp', 'elohim/comp/**']) }, {
        projects: { comp: { dir: 'elohim/comp', steps: ['ci'], run: { kind: 'attested', attestation: { provider: 'github-checks', repo: 'o/comp', check: 'ci' } } } },
      }),
      makeManifest('app', { build: makeStep(['app/**'], ['comp:ci']) }, {
        projects: {
          app: { dir: 'app', steps: ['build'], run: { kind: 'just', recipe: 'gate' } },
          schema: { dir: '.', inputs: { sources: ['elohim/comp'], buildProcess: [] }, run: { kind: 'root-just', recipe: '_gate-schema' } },
        },
      }),
    ];
    const stale = new Map([
      ['comp:ci', ['source: elohim/comp']],
      ['app:build', ['upstream: comp:ci']],
    ]);
    const projects = projectsFromStale(manifests, stale, ['elohim/comp']);
    assert.deepEqual(projects.map(p => p.name), ['comp', 'app', 'schema']);
    assert.deepEqual(projects.find(p => p.name === 'app').reasons, ['upstream: comp:ci']);
    assert.deepEqual(projects.find(p => p.name === 'schema').reasons, ['source: elohim/comp']);
  });

  it('walkGraph is projectsFromStale over its own path-only stale set', () => {
    const manifests = [makeManifest('x', { s: makeStep(['x/**']) }, { projects: { x: { dir: 'x', steps: ['s'], run: { kind: 'just', recipe: 'gate' } } } })];
    assert.deepEqual(walkGraph(manifests, ['x/a.ts']).projects, projectsFromStale(manifests, new Map([['x:s', ['source: x/a.ts']]]), ['x/a.ts']));
  });
});

describe('run classes — the walker exposes each stale step\'s class and the pipeline\'s run class', () => {
  const withClass = (step, cls) => ({ ...step, class: cls });
  const manifests = () => [
    makeManifest('edge', {
      build: makeStep(['edge/src/**']),
      deploy: withClass(makeStep(['edge/manifests/**'], ['build']), 'deploy'),
      validate: withClass(makeStep(['a2o/**']), 'verify'),
      quiesce: withClass(makeStep(['a2o/quiesce/**']), 'measure'),
    }),
  ];

  it('a verify-only change runs at verify', () => {
    const [edge] = walkGraph(manifests(), ['a2o/features/x.feature']).pipelines;
    assert.equal(edge.name, 'edge');
    assert.deepEqual(edge.steps, [{ name: 'validate', class: 'verify' }]);
    assert.equal(edge.runClass, 'verify');
  });

  it('the class is the max over stale steps (verify + measure → verify; + build → build)', () => {
    assert.equal(walkGraph(manifests(), ['a2o/quiesce/q.sh']).pipelines[0].runClass, 'verify');
    assert.equal(walkGraph(manifests(), ['a2o/quiesce/q.sh', 'edge/src/main.rs']).pipelines[0].runClass, 'build');
  });

  it('a step without a class reads as build', () => {
    const [edge] = walkGraph(manifests(), ['edge/src/main.rs']).pipelines;
    assert.deepEqual(edge.steps, [{ name: 'build', class: 'build' }]);
    assert.equal(edge.runClass, 'build');
  });

  it('keeps the pipeline reasons it always reported', () => {
    const [edge] = walkGraph(manifests(), ['edge/manifests/a.yaml']).pipelines;
    assert.deepEqual(edge.reasons, ['source: edge/manifests/a.yaml']);
    assert.equal(edge.runClass, 'deploy');
  });
});

describe('Cargo integration-test selection in the real manifests', () => {
  const manifests = loadManifests(resolve(dirname(fileURLToPath(import.meta.url)), '../..'));
  for (const path of ['steward/node/tests/config_test.rs', 'steward/node/tests/fixtures/config.toml']) {
    it(`${path} selects steward-node and leaves both pipeline walks empty`, () => {
      const result = walkGraph(manifests, [path]);
      assert.ok(result.projects.some(project => project.name === 'steward-node'));
      assert.deepEqual(result.pipelines, []);
      assert.deepEqual(walkGraph(manifests, [path], { ci: true }).pipelines, []);
    });
  }

  it('a new test-only target selects the coverage audit without dispatching Steward', () => {
    const path = 'steward/node/tests/new_case/main.rs';
    assert.ok(walkGraph(manifests, [path]).projects.some(p => p.name === 'cargo-coverage'));
    assert.deepEqual(walkGraph(manifests, [path], { ci: true }).pipelines, []);
  });

  it('nested Rust helpers select memory-ceremony while unrelated top-level targets stay scoped', () => {
    const selectsMemory = file => walkGraph(manifests, [`elohim/eprfs/epr-cli/tests/${file}`])
      .projects.some(project => project.name === 'memory-ceremony');
    assert.ok(selectsMemory('common/mod.rs'));
    assert.ok(selectsMemory('support/exec_settle.rs'));
    assert.ok(selectsMemory('support/toolchain_pin.rs'));
    assert.ok(!selectsMemory('flow_cites.rs'));
  });

  it('the Steward gate still borrows the production build step', () => {
    const selected = walkGraph(manifests, ['steward/node/src/main.rs']);
    assert.ok(selected.projects.some(project => project.name === 'steward-node'));
    assert.ok(selected.pipelines.some(pipeline => pipeline.name === 'elohim-steward'));
  });
});

// ── A measurement is one by name ─────────────────────────────────────────────────────────────────

describe('REAL manifests: a class label alone makes no measurement', () => {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  const real = () => loadManifests(root);

  it('elohim-app stays selected when both of its gate steps are labelled measure', () => {
    const manifests = real();
    const { content } = manifests.find(row => row.content.gate?.projects?.['elohim-app']);
    const { steps } = content.gate.projects['elohim-app'];
    for (const step of steps) content.steps[step].class = 'measure';
    const stale = new Map(steps.map(step => [`${content.pipeline}:${step}`, ['source: x']]));
    assert.deepEqual(projectsFromStale(manifests, stale, []).map(project => project.name), ['elohim-app']);
  });

  it('a listed measurement is never selected, and with inputs of its own it is a gate', () => {
    const manifests = real();
    const { content } = manifests.find(row => row.content.gate?.projects?.['measure-build-forecast']);
    const stale = new Map([[`${content.pipeline}:measure-build-forecast`, ['source: x']]]);
    assert.deepEqual(projectsFromStale(manifests, stale, []), []);
    content.gate.projects['measure-build-forecast'].inputs = { sources: ['x'] };
    assert.deepEqual(projectsFromStale(manifests, stale, []).map(project => project.name), ['measure-build-forecast']);
  });
});

// ── Row 169: a test-only change to a path crate selects the crate's own test step ────────────────

describe('REAL manifests: a change under elohim/epr-rea/tests selects its own test step and no consumer', () => {
  const manifests = loadManifests(resolve(dirname(fileURLToPath(import.meta.url)), '../..'));
  const testsOnly = [
    'elohim/epr-rea/tests/feedback_forms.rs',
    'elohim/epr-rea/tests/fixtures/feedback-forms/form-0001/store/state.json',
  ];
  // The ten pipelines the measured walk of row 169 recorded for those two paths before the
  // consumers' sources were narrowed (path mode); a compiled input must still select every one.
  const consumers = ['cargo-bridge', 'jenkins-bridge', 'k8s-bridge', 'elohim-ark', 'elohim-epr', 'elohim-eprfs',
    'elohim-edge', 'elohim-placement', 'elohim-orchestrator', 'elohim-steward'];
  const names = result => result.pipelines.map(p => p.name);
  const steps = result => result.pipelines.flatMap(p => p.steps.map(s => `${p.name}:${s.name}`));

  for (const ci of [false, true]) {
    const mode = ci ? 'CI prediction' : 'path walk';

    it(`${mode}: tests and fixtures select elohim-epr's rust-build-test, and no build or deploy of a consumer`, () => {
      const result = walkGraph(manifests, testsOnly, { ci });
      assert.deepEqual(names(result), ['elohim-epr']);
      assert.ok(steps(result).includes('elohim-epr:rust-build-test'));
      for (const step of steps(result)) {
        assert.doesNotMatch(step, /build-storage|build-edge-image|deploy/, step);
      }
      for (const pipeline of ['elohim-edge', 'elohim-steward']) assert.ok(!names(result).includes(pipeline), pipeline);
      const projects = result.projects.map(p => p.name);
      assert.ok(projects.includes('elohim-epr'), 'the crate\'s own gate project still runs its tests');
      for (const project of ['elohim-storage', 'epr-storage', 'steward-node', 'eprfs', 'orchestrator', 'elohim-ark',
        'elohim-placement', 'cargo-bridge', 'jenkins-bridge', 'k8s-bridge']) {
        assert.ok(!projects.includes(project), project);
      }
    });

    for (const compiled of ['elohim/epr-rea/src/model.rs', 'elohim/epr-rea/Cargo.toml']) {
      it(`${mode}: ${compiled} still selects every consumer`, () => {
        const result = walkGraph(manifests, [compiled], { ci });
        // CI does not dispatch the manual-only steward pipeline, here or before the narrowing.
        for (const pipeline of consumers.filter(name => !(ci && name === 'elohim-steward'))) {
          assert.ok(names(result).includes(pipeline), pipeline);
        }
        assert.ok(steps(result).includes('elohim-edge:cargo-build-storage'));
        if (ci) {
          assert.ok(steps(result).includes('elohim-edge:build-edge-image'));
          assert.ok(steps(result).includes('elohim-edge:deploy-manifests'));
        } else {
          assert.deepEqual(names(result), consumers);
        }
        const projects = result.projects.map(p => p.name);
        for (const project of ['elohim-storage', 'epr-storage', 'steward-node']) assert.ok(projects.includes(project), project);
      });
    }
  }
});
