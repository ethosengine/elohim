// Failure-level lines in a running gate's output, recognized as they print.
//
// A recognized line is a hint for whoever is reading the run; it never decides
// anything. The gate's verdict is its exit status (gate-runner.mjs), and the
// failure class recorded on the cycle row is classifyFailure's reading of the
// signals gathered here (gate-cycle.mjs). Spec:
// genesis/docs/superpowers/specs/2026-10-26-gate-live-failure-channel-design.md

import { createHash } from 'crypto';

// eslint-disable-next-line no-control-regex
const ANSI = /\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07]*\x07/g;

export const MAX_EXCERPT_LINES = 20;
export const MAX_EXCERPT_BYTES = 2048;
export const MAX_FAILURES = 200;

export function stripAnsi(line) {
  return line.replace(ANSI, '');
}

/** Build-invariant normalization, ported from .claude/scripts/ci-harvest.py normalize(). */
export function normalize(line) {
  return stripAnsi(line)
    .replace(/\s+/g, ' ').trim()
    .replace(/\b\d{1,3}(?:\.\d{1,3}){3}\b/g, '#')
    .replace(/\b[a-z0-9]+(?:-[a-z0-9]+)*-[a-z0-9]{5}-[a-z0-9]{5}-[a-z0-9]{5}\b/g, '#')
    .replace(/:\d+(?::\d+)?/g, ':#')
    .replace(/\b[0-9a-f]{7,64}\b/g, '#')
    .replace(/\b\d+(?:\.\d+)?(?:ms|s|m|h)\b/g, '#')
    .replace(/\b20\d{2}-\d{2}-\d{2}[T ][\d:.]+\S*/g, '#')
    .slice(0, 300);
}

export function fingerprint(project, cls, identifier) {
  return createHash('sha256').update(`${project}|${cls}|${identifier}`).digest('hex').slice(0, 12);
}

// Each rule reads one line. `cls` names the failure; `detail` rules add text to a
// failure already raised (cargo prints `test x ... FAILED` long before its panic).
const RULES = [
  { cls: 'test', re: /^test (.+?) \.\.\. FAILED$/, locus: m => ({ test: m[1] }) },
  { cls: 'test', re: /^\s*[×✗]\s+(.+?)(?:\s+\d+(?:\.\d+)?\s*ms)?$/, locus: m => ({ test: m[1] }) },
  { cls: 'test', re: /^\s*✖\s+(.+?)(?:\s+\(\d+(?:\.\d+)?ms\))?$/, locus: m => ({ test: m[1] }), skip: m => /^\d+ problems?\b/.test(m[1]) || /^failing tests:?$/.test(m[1]) },
  { cls: 'test', re: /^not ok \d+ - (.+)$/, locus: m => ({ test: m[1] }) },
  { cls: 'test', re: /^\s*FAIL\s+(\S+)(?:\s+>\s+(.+))?$/, locus: m => (m[2] ? { file: m[1], test: m[2] } : { file: m[1] }) },
  { cls: 'test', re: /^FAILED (\S+::\S+)/, locus: m => ({ test: m[1] }) },
  // vitest and node print the assertion under a failure already raised; it is a signal, not a second failure.
  { cls: 'test', re: /\bAssertionError\b/, signalOnly: true },
  { cls: 'compile', re: /^(.+?)\((\d+),\d+\): error (TS\d+): (.+)$/, locus: m => ({ file: m[1], line: Number(m[2]) }) },
  { cls: 'compile', re: /^(.+?):(\d+):\d+ - error (TS\d+): (.+)$/, locus: m => ({ file: m[1], line: Number(m[2]) }) },
  { cls: 'compile', re: /^error(?:\[E\d+\])?: (?!could not compile|aborting due to|test failed|[Rr]ecipe `|\d+ previous error)(.+)$/, locus: () => ({}), rust: true },
  { cls: 'format', re: /^Diff in (\S+?)(?::(\d+))?(?: at line (\d+))?:?\s*$/, locus: m => ({ file: m[1], line: Number(m[2] || m[3]) || undefined }) },
  { cls: 'lint', re: /^\s+(\d+):\d+\s+error\s+(.+?)\s{2,}(\S+)$/, locus: (m, ctx) => ({ file: ctx.lastPath, line: Number(m[1]) }) },
  // eprfs-produce.sh kept a green gate's bytes from siblings (row 29.2: the build environment's C
  // compiler built above the target's declared level). A notice, never a failure: the agent hears
  // it, but it counts in no red measure (failures, first red, signals, outlook, sibling red), and it
  // explains no red step (end()). A `put skipped` line is routine and raises nothing. Before the
  // env rule below, whose words a finding may quote.
  { notice: 'offer-withheld', re: /^\[gate\] (epr producer put withheld \(.+; gate remains green\))$/ },
  { cls: 'env', re: /No space left on device|Cannot allocate memory|signal: 9, SIGKILL|\(signal: 15, SIGTERM/, locus: () => ({}) },
  // run-local-gate.sh's slot preflight (the cargo slot changed checkout and its local crates must be
  // forgotten). BLOCKED is the environment's (python3 or `cargo metadata` failed): exit 73, no
  // verdict. The other is the source's (no package, a malformed name): exit 2, a code red.
  { cls: 'env', re: /^gate \S+: BLOCKED \(environment\): (.+)$/, locus: () => ({}) },
  { cls: 'compile', re: /^gate \S+: the cargo workspace at (\S+) cannot be enumerated for the slot preflight: /, locus: m => ({ file: `${m[1]}/Cargo.toml` }) },
  // The orchestrator suite's named half (suite-run.mjs, gate-runner.mjs): reds with no test line of their own.
  { cls: 'test', re: /^\[suite\] named: skipped and not in allowedSkips: (\S+) › (.+?) \([^()]*\)$/, locus: m => ({ file: m[1], test: m[2] }) },
  { cls: 'test', re: /^\[suite\] named: group (\d+) wrote no skip report/, locus: m => ({ test: `named group ${m[1]} skip report` }) },
  { cls: 'step', re: /^\[suite\] named group \((\S+)\) failed with (\S+): (\d+) file\(s\)$/, locus: m => ({ test: `named group (${m[1]})` }) },
  { cls: 'step', re: /^\[gate\] (\S+) evidence: not recorded \(the named half did not report/, locus: () => ({}) },
];

const STEP_FAILED = /^error: [Rr]ecipe `(.+?)` failed(?: on line \d+)? with exit code (\d+)/;
const GATE_STEP_FAILED = /^gate-steps: ([a-zA-Z0-9_-]+) failed with exit code (\d+)$/;
const CARGO_TEST_BLOCK = /^---- (.+?) stdout ----$/;
const PANIC = /panicked at (?:'.*?', )?([^\s:]+\.rs):(\d+)(?::\d+)?/;
const RUST_LOCUS = /^\s*--> ([^\s:]+):(\d+)(?::\d+)?/;
const RUST_LINT = /^\s*= note: `-D [\w:-]+`|#\[deny\(|^\s*= help: for further information visit https:\/\/rust-lang\.github\.io\/rust-clippy/;
const ESLINT_PATH = /^(\/\S+|[\w./-]+\.(?:[cm]?[jt]sx?|vue|html))$/;
const TEST_OUTPUT = /^running \d+ tests?$|^test result: |^\s*RUN\s+v\d|^ (?:Test Files|Tests)\s+\d|^# (?:tests|pass|fail) \d|^ℹ tests \d/;
const RECIPE_STARTED = /^\s+(?:Compiling|Checking|Finished|Running|Fresh|Doc-tests) |^running \d+ tests?$|^\s*RUN\s+v\d|^> \S/;
const PREFLIGHT = /^gate \S+: (?:pinned Rust toolchain|cargo workspace and targetDir|unsupported run kind)/;
const PREFLIGHT_SOURCE = /^gate \S+: the cargo workspace at \S+ cannot be enumerated for the slot preflight: /;
const PREFLIGHT_BLOCKED = /^gate \S+: BLOCKED \(environment\): /;

function boundedExcerpt(lines) {
  const kept = [];
  let bytes = 0;
  for (const line of lines.slice(0, MAX_EXCERPT_LINES)) {
    const size = Buffer.byteLength(line, 'utf8') + 1;
    if (bytes + size > MAX_EXCERPT_BYTES) break;
    kept.push(line);
    bytes += size;
  }
  return kept.join('\n');
}

/**
 * A line-at-a-time recognizer. `emit(event)` receives `failure`, `detail`,
 * `step-failed` and `notice` events in the order the gate printed them; `signals()` is the
 * input classifyFailure reads.
 */
export function createRecognizer({ project, emit, now = () => Date.now() }) {
  const seen = new Set();
  const overflowSeen = new Set();
  const signals = { recipeStarted: false, assertionFailed: false, compilerError: false, testOutput: false };
  const started = now();
  let firstRedMs = null;
  let failures = 0;
  const noticed = new Set();
  let overflow = 0;
  let lastPath = null;
  let block = null; // { kind: 'cargo-test' | 'rust', lines, event }
  const failedSteps = new Map(); // step name -> first non-zero exit printed for it

  // A non-red fact (gate-live 'notice'): emitted once per distinct text, bounded to the schema's
  // one line of 512 characters, and touching no failure count, first-red time or signal.
  function notify(cls, text) {
    const line = text.slice(0, 512);
    if (noticed.has(`${cls}\u0000${line}`) || noticed.size >= MAX_FAILURES) return;
    noticed.add(`${cls}\u0000${line}`);
    emit({ kind: 'notice', project, notice: { class: cls, text: line } });
  }

  function raise(cls, locus, text, extra = {}) {
    if (cls === 'test') signals.assertionFailed = true;
    if (cls === 'compile' || cls === 'lint' || cls === 'format') signals.compilerError = true;
    const identifier = locus.test || `${locus.file || ''}:${normalize(text)}`;
    const fp = fingerprint(project, cls, identifier);
    if (seen.has(fp)) return null;
    if (failures >= MAX_FAILURES) {
      // Saturate when dedupe fills, rather than count repeated untracked failures.
      if (!overflowSeen.has(fp) && overflowSeen.size < 4 * MAX_FAILURES) {
        overflowSeen.add(fp);
        overflow += 1;
      }
      return null;
    }
    seen.add(fp);
    failures += 1;
    if (firstRedMs === null) firstRedMs = now() - started;
    const failure = { class: cls, fingerprint: fp, locus: clean(locus), nth: failures, excerpt: text };
    const event = { kind: 'failure', project, failure, ...extra };
    emit(event);
    return event;
  }

  function closeBlock() {
    if (!block) return;
    const { kind, lines, ref } = block;
    block = null;
    if (kind === 'cargo-test') {
      const panic = lines.map(l => PANIC.exec(l)).find(Boolean);
      const locus = { test: ref, ...(panic ? { file: panic[1], line: Number(panic[2]) } : {}) };
      const fp = fingerprint(project, 'test', ref);
      if (!seen.has(fp)) raise('test', locus, lines[0] || ref);
      if (!seen.has(fp)) return;
      emit({ kind: 'detail', project, failure: { class: 'test', fingerprint: fp, locus: clean(locus), excerpt: boundedExcerpt(lines) } });
      return;
    }
    // A rust diagnostic: its first line names it, `-->` names the place, and a
    // `-D` note says clippy denied a warning rather than the compiler refusing.
    const cls = lines.some(l => RUST_LINT.test(l)) ? 'lint' : 'compile';
    const at = lines.map(l => RUST_LOCUS.exec(l)).find(Boolean);
    raise(cls, at ? { file: at[1], line: Number(at[2]) } : {}, boundedExcerpt(lines));
  }

  function push(raw) {
    const line = stripAnsi(raw).replace(/\r$/, '');
    if (!signals.recipeStarted && (PREFLIGHT.test(line) || PREFLIGHT_BLOCKED.test(line))) signals.preflight = 'refused';
    if (!signals.recipeStarted && PREFLIGHT_SOURCE.test(line)) signals.preflight = 'source';
    if (RECIPE_STARTED.test(line)) signals.recipeStarted = true;
    if (TEST_OUTPUT.test(line)) signals.testOutput = true;

    if (block) {
      const ends = block.kind === 'cargo-test'
        ? CARGO_TEST_BLOCK.test(line) || /^(?:failures:|test result: )/.test(line)
        : line.trim() === '' || /^(?:error|warning)(?:\[\w+\])?: /.test(line);
      if (!ends) {
        if (block.lines.length < MAX_EXCERPT_LINES * 2) block.lines.push(line);
        return;
      }
      closeBlock();
    }

    const testBlock = CARGO_TEST_BLOCK.exec(line);
    if (testBlock) { block = { kind: 'cargo-test', ref: testBlock[1], lines: [] }; return; }

    const step = STEP_FAILED.exec(line) || GATE_STEP_FAILED.exec(line);
    if (step) {
      signals.recipeStarted = true;
      const exit = Number(step[2]);
      // A printed "exit code 0" is no failed step (E6 #2; the schema refuses one).
      if (exit === 0) return;
      if (!failedSteps.has(step[1])) failedSteps.set(step[1], exit);
      emit({ kind: 'step-failed', project, step: step[1], exit });
      return;
    }

    if (ESLINT_PATH.test(line.trim())) lastPath = line.trim();
    for (const rule of RULES) {
      const m = rule.re.exec(line);
      if (!m || rule.skip?.(m)) continue;
      if (rule.rust) { block = { kind: 'rust', lines: [line] }; return; }
      if (rule.signalOnly) { signals.assertionFailed = true; return; }
      if (rule.notice) { notify(rule.notice, m[1]); return; }
      raise(rule.cls, rule.locus(m, { lastPath }), line);
      return;
    }
  }

  return {
    push,
    /**
     * `exitCode`: the child's status, once known. A child that exited non-zero with no failure this
     * recognizer could name (a Gherkin parse error) gets one `step` failure per distinct failed step,
     * raised like any other (fingerprint, nth, summary count), so every red gate is heard; a child
     * that exited 0 never does, whatever it printed (E6 #2, DoD-4 receipt 2026-11-18). A notice (a
     * withheld offer) is no failure, so it never stands in for one.
     */
    end(exitCode) {
      closeBlock();
      if (exitCode === undefined || exitCode === 0 || failures > 0) return;
      for (const [name, exit] of failedSteps) {
        raise('step', {}, `${name} exited ${exit} with no failure line this recognizer knows`, { step: name });
      }
    },
    signals: () => ({ ...signals }),
    summary: () => ({ failures, overflow, firstRedSeconds: firstRedMs === null ? null : firstRedMs / 1000 }),
  };
}

function clean(locus) {
  return Object.fromEntries(Object.entries(locus).filter(([, v]) => v !== undefined && v !== null && !Number.isNaN(v)));
}
