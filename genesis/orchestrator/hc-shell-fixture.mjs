// A sourced mesh script normally discovers the host's tools and household. Gate fixtures
// see only their declared tools, an empty home and scratch locations for service discovery.
import { spawnSync } from 'node:child_process';
import { accessSync, constants, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, delimiter, join } from 'node:path';

// A fixture whose tool is missing at fixture time does not run: the suite's NOT RUN exit.
export const HC_NOT_RUN_EXIT = 73;

const quote = value => "'" + value.replaceAll("'", "'\\''") + "'";

export function runHcFixture(file, { cwd, env, probes, spawn = spawnSync, report = console.error }) {
  const root = mkdtempSync(join(tmpdir(), 'hc-gate-'));
  try {
    const bin = join(root, 'bin');
    const log = join(root, 'failed-tools');
    mkdirSync(bin);
    const paths = env.PATH.split(delimiter).filter(Boolean);
    for (const [tool] of probes) {
      if (tool.includes('/')) continue; // Absolute interpreter or kernel capability probe.
      const executable = paths.map(dir => join(dir, tool)).find(path => {
        try { accessSync(path, constants.X_OK); return true; } catch { return false; }
      });
      if (!executable) {
        // The tool passed the probe before the run and is gone now (backlog row 229): the device
        // lacks it, which is NOT RUN (73), never a red.
        const line = `${tool} does not resolve on PATH at fixture time (it resolved at the probe; install ${tool}, then rerun: just gate orchestrator-tree)`;
        report(file + ': NOT RUN: ' + line);
        return { status: HC_NOT_RUN_EXIT, notRun: line };
      }
      const target = join(bin, tool);
      // These programs execute a child (which may deliberately refuse). Preserve exec/PID
      // and process-group identity, especially for the detached storage fixture.
      if (['bash', 'env', 'nohup', 'setsid'].includes(tool)) {
        symlinkSync(executable, target);
        continue;
      }
      // grep/cmp report no match or different bytes with status one.
      // Other external failures must survive pipelines, command substitutions and "|| true".
      const acceptsFalse = ['grep', 'cmp'].includes(tool);
      // mkdir is the atomic claim operation. A second claim on the same existing fixture
      // directory must return one; failing to create a fresh directory is an error.
      const claimCheck = tool === 'mkdir' ? [
        'if [ "$rc" -eq 1 ] && [ "$#" -eq 1 ] && [ -d "$1" ]; then',
        '  case "$1" in */initialization-continuation|*/initialization-continuation/resume-existing) exit 1;; esac',
        'fi',
      ] : [];
      // These two fixtures exercise Python validators that return one for a negative verdict.
      // Interpreter and utility failures on the remaining calls must surface.
      const pythonPredicate = [];
      if (tool === 'python3' && basename(file) === 'hc-mesh-lamad-readiness.test.sh') {
        pythonPredicate.push('if [ "$rc" -eq 1 ] && [ "$1" = - ]; then',
          '  case "$2" in */mesh-lamad-ready.*) exit 1;; esac', 'fi');
      }
      if (tool === 'python3' && basename(file) === 'hc-mesh-initialization-continuation.test.sh') {
        pythonPredicate.push('if [ "$rc" -eq 1 ] && [ "$1" = - ]; then',
          '  case "$3" in proof|verify|inventory|prelaunch) exit 1;; esac', 'fi',
          // initialization_app_identities passes these only to the installed-app JSON validator.
          'if [ "$rc" -eq 1 ] && [ "$1" = -c ] && [ -n "$MESH_IDENTITY_PEER" ] && [ -n "$STEWARD_APP_ID" ]; then exit 1; fi');
      }
      const script = [
        '#!/bin/sh', quote(executable) + ' "$@"', 'rc=$?', ...claimCheck, ...pythonPredicate,
        'if [ "$rc" -gt ' + (acceptsFalse ? 1 : 0) + ' ]; then',
        '  printf "%s exited %s\\n" ' + quote(tool) + ' "$rc" >> ' + quote(log),
        'fi', 'exit "$rc"', '',
      ].join('\n');
      writeFileSync(target, script, { mode: 0o755 });
    }
    const shellEnv = join(root, 'bashenv');
    writeFileSync(shellEnv, 'command_not_found_handle() { printf "undeclared tool %s\\n" "$1" >> '
      + quote(log) + '; return 127; }\n');
    const fixture = join(root, 'fixture');
    const empty = join(root, 'absent');
    mkdirSync(fixture);
    const result = spawn('bash', [file], { cwd, stdio: 'inherit', env: {
      PATH: bin, BASH_ENV: shellEnv, HOME: fixture, TMPDIR: fixture, LANG: 'C.UTF-8', TZ: 'UTC',
      MESH_DIR: join(fixture, 'mesh'), MESH_FORK_BIN_DIRS: empty, MESH_TOOLS_DIR: empty,
      MESH_RELAY_BIN: empty, STORAGE_BIN: empty, DOORWAY_BIN: empty, DBTOOL_BIN: empty,
      ARK_BIN: empty, BEACON_BIN: empty, HOLOCHAIN_BIN: empty, HC_BIN_DIR: empty, MONGOD_BIN: '/bin/false',
      GIT_CONFIG_NOSYSTEM: '1',
    } });
    if (existsSync(log)) {
      report('FAIL ' + file + ': ' + readFileSync(log, 'utf8').trim().split('\n').join(', '));
      return { ...result, status: result.status || 1 };
    }
    return result;
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}
