/**
 * Cucumber-JS configuration.
 *
 * Named profiles target specific environments:
 *   default  — all features (requires tags to scope execution)
 *   alpha    — doorway-alpha environment
 *   local    — local dev stack
 *   mesh     — Act I, the household mesh this run owns (`just test mesh`)
 *   browser  — Playwright browser tests (E2E_DEVICE_MODE=playwright)
 *   genesis  — includes aspirational BDD scenarios from genesis docs
 *
 * Run with: npx cucumber-js -p alpha --tags '@e2e'
 *
 * NOTE: For .mjs config files, cucumber-js treats the default export as the
 * default profile. To enable multiple profiles, `default` must be a function
 * that returns the profile map (see cucumber-js from_file.js).
 */

// Where the base profile writes its machine- and human-readable reports.
//
// These are env-overridable because cucumber-js MERGES the config's `format`
// list with the CLI's `--format` flags rather than replacing it: a stage that
// names its own `--format json:reports/cucumber-report-<stage>.json` still gets
// a SECOND, byte-identical copy at the generic path below. The genesis
// pipeline archives `cucumber-report*.json` as a glob, so that second copy was
// ingested by the CucumberReport plugin as a third, phantom run — the browser
// stage's failures counted twice in the "Found N failed steps" headline
// (verified byte-identical in builds #1340/#1342; see
// genesis/data/timeline/backlog/ci-cucumber-report-plugin-double-counts-browser-json.md).
//
// A stage that owns its own report sets these so exactly one JSON is written
// per run. Unset (local dev, `just test`, ad-hoc runs) the paths are unchanged.
import { MESH_PROFILE_TAGS } from './mesh-profile.mjs';

const jsonReportPath = process.env.CUCUMBER_JSON_REPORT || 'reports/cucumber-report.json';
const htmlReportPath = process.env.CUCUMBER_HTML_REPORT || 'reports/cucumber-report.html';

const base = {
  requireModule: ['tsx'],
  // Step, hook and helper files live at `steps/*.ts` and `steps/<domain>/*.ts`. The glob is
  // deliberately NOT `steps/**/*.ts`: that also loads `steps/<domain>/__tests__/*.test.ts`, whose
  // `node:test` cases then RUN inside the cucumber process and patch `globalThis.fetch` while they
  // do — any scenario whose first fetch lands in that window fails with "unexpected fetch in test".
  // Unit tests run through `pnpm test:unit`, never through cucumber.
  require: ['steps/*.ts', 'steps/*/*.ts'],
  format: ['progress-bar', ['html', htmlReportPath], ['json', jsonReportPath]],
  formatOptions: { snippetInterface: 'async-await' },
};

export default function () {
  return {
    'custody-rehearsal': {
      requireModule: ['tsx'],
      require: ['steps/compute/artifact-store-stewarded.steps.ts'],
      paths: [
        'features/storage/artifact-store-stewarded.feature',
        'features/compute/service-contribution-accounted.feature',
        'features/storage/infrastructure-reciprocity.feature',
      ],
      tags: '@custody-rehearsal',
      format: ['progress'],
    },
    // Cuts links and kills processes, so it runs only through scripts/f3/confined.sh.
    'partition-recovery': {
      requireModule: ['tsx'],
      require: [
        'steps/devflow/devices-share-one-berth.steps.ts',
        'steps/devflow/landing-queue.steps.ts',
      ],
      paths: ['features/devflow/landing-queue.feature'],
      tags: '@confined',
      format: ['progress', ['json', jsonReportPath]],
    },
    'build-forecast': {
      requireModule: ['tsx'],
      require: ['steps/devflow/build-forecast.steps.ts'],
      paths: ['features/devflow/build-forecast.feature'],
      format: ['progress'],
    },
    'household-peers': {
      requireModule: ['tsx'],
      require: ['steps/dataplane/household-peers-connected.steps.ts'],
      paths: ['features/dataplane/household-peers-connected.feature'],
      format: ['progress'],
    },
    'station-rollup': {
      requireModule: ['tsx'],
      require: ['steps/devflow/station-rollup.steps.ts'],
      paths: ['features/devflow/station-identity.feature'],
      tags: '@concern:agents-arrive-briefed',
      format: ['progress'],
    },
    'standing-presence': {
      requireModule: ['tsx'],
      require: ['steps/compute/standing-presence.steps.ts'],
      paths: ['features/compute/standing-presence.feature'],
      format: ['progress'],
    },
    'acceptance-reconciliation': {
      requireModule: ['tsx'],
      require: ['steps/devflow/acceptance-aware-reconciliation.steps.ts'],
      paths: ['features/devflow/acceptance-aware-reconciliation.feature'],
      format: ['progress'],
    },
    'device-declared-target': {
      requireModule: ['tsx'],
      require: ['steps/devflow/device-declared-target.steps.ts'],
      paths: ['features/devflow/device-declared-target.feature'],
      format: ['progress'],
    },
    default: { ...base, paths: ['features/**/*.feature'] },
    'work-composition': {
      requireModule: ['tsx'],
      require: ['steps/devflow/work-composition.steps.ts'],
      paths: ['features/devflow/work-composition.feature'],
      format: ['progress'],
    },
    'local-view-board': {
      requireModule: ['tsx'],
      require: ['steps/devflow/local-view-board.steps.ts'],
      paths: ['features/devflow/local-view-board.feature'],
      format: ['progress'],
    },
    'app-lifecycle': {
      requireModule: ['tsx'],
      require: ['steps/devflow/portable-app-lifecycle.steps.ts'],
      paths: ['features/devflow/portable-app-lifecycle.feature'],
      tags: '@lifecycle-contract and not @wip',
      format: ['progress'],
    },
    // The real-workspace half uses existing peer daemons; local scenarios keep their own fixtures.
    'devices-share-one-berth': {
      requireModule: ['tsx'],
      require: [
        'steps/devflow/devices-share-one-berth.steps.ts',
        'steps/devflow/devices-share-one-berth-workspace.steps.ts',
        'steps/devflow/work-follow.steps.ts',
        'steps/devflow/station-live-session.steps.ts',
      ],
      paths: [
        'features/devflow/devices-share-one-berth.feature',
        'features/devflow/station-live-session.feature',
      ],
      format: ['progress'],
    },
    // Isolated native fixtures: no deployed environment or global E2E hooks.
    'declared-views': {
      requireModule: ['tsx'],
      require: ['steps/devflow/declared-local-views.steps.ts'],
      paths: ['features/devflow/declared-local-views.feature'],
      format: ['progress'],
    },
    ceremony: {
      requireModule: ['tsx'],
      require: ['steps/devflow/ceremony-reconciliation.steps.ts'],
      paths: ['features/devflow/ceremony-reconciliation.feature'],
      format: ['progress'],
    },
    'collective-memory': {
      requireModule: ['tsx'],
      require: ['steps/devflow/collective-memory.steps.ts'],
      paths: ['features/devflow/collective-memory.feature'],
      format: ['progress'],
    },
    'rust-style': {
      requireModule: ['tsx'],
      // The cargo guard rides along: this narrow require list bypasses the `steps/*/*.ts` glob, and
      // without it a runner with no cargo FAILS the scenario instead of skipping it.
      require: ['steps/devflow/cargo-toolchain.guard.ts', 'steps/devflow/rust-style.steps.ts'],
      paths: ['features/devflow/rust-style.feature'],
      format: ['progress'],
    },
    // Native envelopes, facet stores and runtime ancestry are isolated fixtures.
    'session-envelope': {
      requireModule: ['tsx'],
      require: ['steps/devflow/session-envelope.steps.ts'],
      paths: ['features/devflow/session-envelope.feature'],
      format: ['progress'],
    },
    // A workspace arriving as one of its person's devices: the real `epr` against a temp
    // repository and two key files outside it (the ceremony's "no key crosses" is checkable).
    'device-arrival': {
      requireModule: ['tsx'],
      require: ['steps/devflow/workspace-device-arrival.steps.ts'],
      paths: ['features/devflow/workspace-device-arrival.feature'],
      format: ['progress'],
    },
    // Isolated household-tool fixture: a real evaluator with private git history and bin store.
    'epr-follows-head': {
      requireModule: ['tsx'],
      require: ['steps/devflow/epr-follows-its-head.steps.ts'],
      paths: ['features/devflow/epr-follows-its-head.feature'],
      format: ['progress'],
    },
    // Scoped saga profile: cucumber-js MERGES a profile's paths with CLI
    // positionals instead of replacing them, so running the saga dir under
    // `default` executes ~800+ scenarios (content ingests included) — a heavy
    // write event that re-churns the mesh being measured (2026-08-16 Q10
    // finding). Measure saga with `--profile saga`, never bare CLI paths.
    saga: { ...base, paths: ['features/dataplane/resiliency-saga/**/*.feature'] },
    // The sponsored CI runner's story, run from the requester's desk against the household with
    // CI_RUNNER_A2O_CONFIG (genesis/agentic/compute/runner-fixture.sh) and
    // ELOHIM_CLUSTER_STATE_PATH_OVERRIDE=genesis/manifests/cluster-state.act1-household.yaml. Not a
    // `just test mesh` lane: a stage this story submits claims the household lease for its guest,
    // so the requester must not hold it while the stage runs.
    'ci-runner': {
      ...base,
      paths: ['features/compute/ci-runner-stewarded.feature'],
      worldParameters: { env: 'mesh' },
      tags: '@e2e and not @wip',
    },
    // Act I — THE HOUSEHOLD. Runs against a mesh this run OWNS (`just mesh start` + `just mesh
    // prologue`, or the CI mesh stage). `paths` is the whole tree on purpose: an act is declared by
    // TAG, not by directory — Act I scenarios live in features/dataplane, features/auth,
    // features/lms and features/qahal alike.
    //
    // SCOPING: cucumber MERGES a profile's `paths` with CLI positionals rather than replacing them,
    // so `cucumber-js --profile mesh features/x.feature` runs the WHOLE tree plus that file. To
    // scope, run with a generated config that has this profile MINUS `paths` — that is exactly what
    // `just test mesh <path-or-tags>` does (see genesis/a2o/LAYERS.md § Running the mesh lane).
    //
    // The env this profile expects is emitted by `app/elohim-app/scripts/hc-mesh-prologue.sh`
    // (`just mesh prologue`), whose "a2o env" block exports:
    //   E2E_DOORWAY_ALPHA / E2E_DOORWAY_B / E2E_DOORWAY_BETA
    //   E2E_STORAGE_URL / E2E_STORAGE_B / E2E_STORAGE_<PEER>   (MATTHEW, JESSICA, JAMES)
    //   E2E_DOORWAY_POOL_STORAGE_URLS
    //   E2E_HOUSEHOLD_FIXTURE_PATH=genesis/local-dev/household-dowell/household-fixture.json  (processControl)
    //   ELOHIM_CLUSTER_STATE_PATH_OVERRIDE=genesis/manifests/cluster-state.act1-household.yaml
    //   ELOHIM_REMOTE_COMPUTE_STATUS=unavailable
    // plus CUCUMBER_JSON_REPORT=genesis/local-dev/household-dowell/reports/mesh.json so exactly one JSON report
    // is written per run (see the jsonReportPath note above).
    mesh: {
      ...base,
      paths: ['features/**/*.feature'],
      worldParameters: { env: 'mesh' },
      tags: MESH_PROFILE_TAGS,
    },
    // Act I, THE PORTAL. The browser half of the household lane, split out only
    // because it needs a real browser (`E2E_DEVICE_MODE=playwright`) — the
    // scenarios are the same act against the same mesh.
    //
    // It exists because `mesh` above excludes @browser, so until now NOTHING ran
    // the sign-in portal against a mesh this run owns: the only browser profile
    // pointed at `env: 'alpha'`, the deployed fleet. That is the gap hc-mesh.sh
    // names when it says serving the portal "is what lets the browser a2o lane
    // validate a real login before anything is pushed" — the serving was there,
    // the lane to use it was not.
    //
    // Needs `just mesh start` (which serves the portal on THRESHOLD_PORT and
    // proxies it at <doorway>/threshold) + `just mesh prologue` (the cast), and
    // E2E_APP_URL pointed at the doorway, which serves the app itself on the
    // mesh so app and portal share one origin.
    'mesh-browser': {
      ...base,
      paths: ['features/**/*.feature'],
      worldParameters: { env: 'mesh', deviceMode: 'playwright' },
      tags: '@e2e and not @wip and (@browser or @browser-only)',
    },
    alpha: { ...base, paths: ['features/**/*.feature'], worldParameters: { env: 'alpha' } },
    local: { ...base, paths: ['features/**/*.feature'], worldParameters: { env: 'local' } },
    browser: {
      ...base,
      paths: ['features/browser/**/*.feature'],
      worldParameters: { env: 'alpha', deviceMode: 'playwright' },
    },
    genesis: {
      ...base,
      paths: ['features/**/*.feature', '../docs/content/elohim-protocol/**/*.feature'],
    },
    testnet: {
      ...base,
      // The testnet soak features live under elohim/ + deployment/ (compute-allocation,
      // persona-testnet-validation) and carry @requires:alpha-cluster-6peer / @requires:shem, so
      // scope-reconcile moves them to held/ when that capability is down. Glob only those two subtrees
      // in BOTH the live and held trees (the npm script tag-filters to @testnet): globs tolerate an
      // absent held/ tree — explicit paths broke the moment a feature was held — while keeping the
      // gherkin-parse blast radius small (a parse error in an unrelated feature won't abort this run).
      // The substrate-scope Before hook also skips these at runtime while the capability is unavailable.
      paths: [
        'features/elohim/**/*.feature',
        'features/deployment/**/*.feature',
        'held/features/elohim/**/*.feature',
        'held/features/deployment/**/*.feature',
      ],
    },
    delivery: {
      ...base,
      paths: ['features/delivery/**/*.feature'],
      worldParameters: { env: 'alpha' },
    },
    'delivery-browser': {
      ...base,
      paths: ['features/delivery/**/*.feature'],
      worldParameters: { env: 'alpha', deviceMode: 'playwright' },
    },
  };
}
