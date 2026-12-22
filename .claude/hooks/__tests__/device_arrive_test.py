#!/usr/bin/env python3
"""Regression tests for the package-projected device-arrive shell hook."""
from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


HOOK = Path(__file__).resolve().parent.parent / "device-arrive.sh"
NODE_STUB = """#!/bin/sh
printf '%s|%s|%s\\n' "${GATE_LIVE_RUN-<unset>}" "${EPR_BIN-<unset>}" "$*" >> "$NODE_LOG"
exit "${PREFLIGHT_EXIT:-0}"
"""
EPR_STUB = """#!/bin/sh
printf '%s|%s\\n' "${EPR_BIN-<unset>}" "$*" >> "$EPR_LOG"
exit 0
"""


class DeviceArriveTest(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="device-arrive-"))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.project = self.tmp / "project"
        hook_dir = self.project / ".claude" / "hooks"
        hook_dir.mkdir(parents=True)
        shutil.copy(HOOK, hook_dir / "device-arrive.sh")
        preflight = self.project / "genesis" / "orchestrator" / "gate-preflight.mjs"
        preflight.parent.mkdir(parents=True)
        preflight.write_text("// handled by the node stub\n")

        self.bin = self.tmp / "bin"
        self.bin.mkdir()
        self.node = self.bin / "node"
        self.epr = self.bin / "epr"
        for path, body in ((self.node, NODE_STUB), (self.epr, EPR_STUB)):
            path.write_text(body)
            path.chmod(0o755)
        self.node_log = self.tmp / "node.log"
        self.epr_log = self.tmp / "epr.log"

    def run_hook(self, *, preflight_exit: int, epr_bin: str, env_file: Path | None):
        env = dict(os.environ)
        env.update({
            "PATH": f"{self.bin}:{env['PATH']}",
            "EPR_BIN": epr_bin,
            "GATE_LIVE_RUN": "must-not-reach-preflight",
            "PREFLIGHT_EXIT": str(preflight_exit),
            "NODE_LOG": str(self.node_log),
            "EPR_LOG": str(self.epr_log),
        })
        if env_file is None:
            env.pop("CLAUDE_ENV_FILE", None)
        else:
            env["CLAUDE_ENV_FILE"] = str(env_file)
        return subprocess.run(
            ["sh", str(self.project / ".claude" / "hooks" / "device-arrive.sh")],
            capture_output=True,
            text=True,
            env=env,
            timeout=30,
        )

    def test_refused_unsets_for_hook_and_claude_session(self):
        env_file = self.tmp / "claude.env"
        env_file.write_text("KEEP=1\n")
        old = "/fixture/old/epr"

        result = self.run_hook(preflight_exit=3, epr_bin=old, env_file=env_file)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(env_file.read_text(), "KEEP=1\nunset EPR_BIN\n")
        self.assertEqual(
            result.stdout,
            f'[device] EPR_BIN={old} is older than this device\'s head epr; unset for this session. '
            'The terminal that started this session still exports it: run "unset EPR_BIN" there, '
            'or open a new terminal.\n',
        )
        calls = self.epr_log.read_text().splitlines()
        self.assertEqual([line.split("|", 1)[0] for line in calls], ["<unset>"] * 3)
        self.assertEqual(
            [line.split("|", 1)[1] for line in calls],
            ["bin status --tool epr --json", "device arrive", "session open"],
        )
        self.assertTrue(self.node_log.read_text().startswith("<unset>|/fixture/old/epr|"))

    def test_ok_leaves_environment_and_output_unchanged(self):
        env_file = self.tmp / "claude.env"
        env_file.write_text("KEEP=1\n")

        result = self.run_hook(preflight_exit=0, epr_bin=str(self.epr), env_file=env_file)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertEqual(env_file.read_text(), "KEEP=1\n")
        calls = self.epr_log.read_text().splitlines()
        self.assertEqual([line.split("|", 1)[0] for line in calls], [str(self.epr)] * 3)
        self.assertTrue(self.node_log.read_text().startswith(f"<unset>|{self.epr}|"))

    def test_refused_without_claude_env_file_still_reports_and_succeeds(self):
        old = "/fixture/old/epr"

        result = self.run_hook(preflight_exit=3, epr_bin=old, env_file=None)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"[device] EPR_BIN={old} is older than this device's head epr", result.stdout)
        self.assertEqual(len(result.stdout.splitlines()), 1)
        self.assertEqual(
            [line.split("|", 1)[0] for line in self.epr_log.read_text().splitlines()],
            ["<unset>"] * 3,
        )

    def test_check_that_crashes_or_cannot_run_leaves_epr_bin_alone(self):
        # Exit 3 alone is the check's refusal; a crash (1) or a missing node (127) proves nothing.
        for code in (1, 2, 127):
            with self.subTest(exit=code):
                env_file = self.tmp / f"claude-{code}.env"
                env_file.write_text("KEEP=1\n")
                if self.epr_log.exists():
                    self.epr_log.unlink()

                result = self.run_hook(preflight_exit=code, epr_bin=str(self.epr), env_file=env_file)

                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, "")
                self.assertEqual(env_file.read_text(), "KEEP=1\n")
                self.assertEqual(
                    [line.split("|", 1)[0] for line in self.epr_log.read_text().splitlines()],
                    [str(self.epr)] * 3,
                )


GIT_STUB = """#!/bin/sh
printf '%s\\n' "$*" >> "$GIT_LOG"
case "$*" in
  "config --global --get-all safe.directory") [ -n "${GIT_TRUSTED:-}" ] && printf '*\\n'; exit "${GIT_GET_EXIT:-0}" ;;
  "config --global --add safe.directory *") exit "${GIT_ADD_EXIT:-0}" ;;
esac
exit 0
"""
STEP_STUB = """#!/bin/sh
printf '%s\\n' "$(basename "$0")" >> "$STEP_LOG"
exit "${STEP_EXIT:-0}"
"""


class DeviceArriveFullTest(unittest.TestCase):
    """`--full`: the conditions a restart wipes, then arrival (which prints the status) without a session."""

    def setUp(self):
        DeviceArriveTest.setUp(self)
        self.git = self.bin / "git"
        self.git.write_text(GIT_STUB)
        self.git.chmod(0o755)
        tools = self.project / "genesis" / "agentic" / "bin"
        tools.mkdir(parents=True)
        for name in ("embed-model-provision", "device-memory-sync"):
            (tools / name).write_text(STEP_STUB)
        (self.project / ".husky").mkdir()
        (self.project / ".husky" / "hooks-path.mjs").write_text("// handled by the node stub\n")
        self.git_log = self.tmp / "git.log"
        self.step_log = self.tmp / "step.log"
        self.xdg = self.tmp / "xdg"
        self.xdg.mkdir()

    def run_full(self, *, extra=None, args=("--full",)):
        env = dict(os.environ)
        env.pop("EPR_BIN", None)
        env.update({
            "PATH": f"{self.bin}:{env['PATH']}",
            "NODE_LOG": str(self.node_log),
            "EPR_LOG": str(self.epr_log),
            "GIT_LOG": str(self.git_log),
            "STEP_LOG": str(self.step_log),
            "XDG_CONFIG_HOME": str(self.xdg),
            "XDG_CACHE_HOME": str(self.xdg),
        })
        env.update(extra or {})
        return subprocess.run(
            ["sh", str(self.project / ".claude" / "hooks" / "device-arrive.sh"), *args],
            capture_output=True, text=True, env=env, timeout=60,
        )

    def epr_calls(self):
        return [line.split("|", 1)[1] for line in self.epr_log.read_text().splitlines()]

    def test_full_restores_trust_then_arrives_without_a_session(self):
        result = self.run_full()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            self.git_log.read_text().splitlines(),
            ["config --global --get-all safe.directory", "config --global --add safe.directory *"],
        )
        self.assertEqual(self.step_log.read_text().splitlines(), ["embed-model-provision", "device-memory-sync"])
        self.assertIn(".husky/hooks-path.mjs", self.node_log.read_text())
        self.assertEqual(
            self.epr_calls(),
            ["bin status --tool epr --json", "device arrive"],
        )
        self.assertEqual(
            result.stdout.splitlines(),
            [
                "[device] git trust restored (safe.directory *)",
                "[device] ok git hooks path",
                f"[device] ok XDG_CONFIG_HOME={self.xdg}",
                f"[device] ok XDG_CACHE_HOME={self.xdg}",
                "[device] ok embed model",
                "[device] ok device memory",
            ],
        )

    def test_full_leaves_existing_trust_alone(self):
        result = self.run_full(extra={"GIT_TRUSTED": "1"})

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.git_log.read_text().splitlines(), ["config --global --get-all safe.directory"])
        self.assertIn("[device] ok git trust", result.stdout)

    def test_full_offline_or_failing_steps_say_their_cure_and_arrival_still_runs(self):
        result = self.run_full(extra={"STEP_EXIT": "1", "GIT_ADD_EXIT": "1", "XDG_CACHE_HOME": ""})

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("[device] git trust NOT restored", result.stdout)
        self.assertIn("[device] XDG_CACHE_HOME is unset", result.stdout)
        self.assertIn('[device] embed model NOT provisioned (no network, or chromadb missing): run "bash genesis/agentic/bin/embed-model-provision" when online', result.stdout)
        self.assertIn("[device] device memory NOT synced", result.stdout)
        self.assertEqual(self.epr_calls()[1:], ["device arrive"])

    def test_hook_mode_runs_none_of_the_full_steps(self):
        result = self.run_full(args=())

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(self.git_log.exists())
        self.assertFalse(self.step_log.exists())
        self.assertEqual(self.epr_calls(), ["bin status --tool epr --json", "device arrive", "session open"])

    def test_nothing_the_hook_starts_may_download_a_toolchain(self):
        # Arrival's detached worker can run cargo, and inherits this environment.
        guard_log = self.tmp / "guard.log"
        stub = '#!/bin/sh\nprintf "%s\\n" "${RUSTUP_AUTO_INSTALL-unset}" >> "$GUARD_LOG"\nexit "${STUB_EXIT:-0}"\n'
        for path in (self.epr, self.node):
            path.write_text(stub)
        for args in ((), ("--full",)):
            for epr_exit in ("0", "1"):  # 1: no usable epr, so the hook queues the bootstrap build
                with self.subTest(args=args, epr_exit=epr_exit):
                    guard_log.unlink(missing_ok=True)
                    self.run_full(args=args, extra={
                        "GUARD_LOG": str(guard_log), "STUB_EXIT": epr_exit, "RUSTUP_AUTO_INSTALL": "1",
                    })
                    self.assertEqual(set(guard_log.read_text().split()), {"0"})

    def test_unknown_argument_is_refused_with_usage(self):
        result = self.run_full(args=("--bogus",))

        self.assertEqual(result.returncode, 2)
        self.assertIn("usage: device-arrive.sh [--full]", result.stderr)
        self.assertFalse(self.epr_log.exists())

    def test_full_stale_epr_bin_is_ignored_for_the_run_and_no_session_file_is_written(self):
        env_file = self.tmp / "claude.env"
        env_file.write_text("KEEP=1\n")

        result = self.run_full(extra={
            "EPR_BIN": "/fixture/old/epr", "PREFLIGHT_EXIT": "3", "CLAUDE_ENV_FILE": str(env_file),
        })

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(env_file.read_text(), "KEEP=1\n")
        self.assertIn("[device] EPR_BIN=/fixture/old/epr is older than this device's head epr; ignored for this run.", result.stdout)
        self.assertEqual(
            self.epr_log.read_text().splitlines(),
            ["<unset>|bin status --tool epr --json", "<unset>|device arrive"],
        )

    def test_full_without_a_usable_epr_queues_no_bootstrap_and_says_so(self):
        self.epr.write_text('#!/bin/sh\nprintf \'%s|%s\\n\' "${EPR_BIN-<unset>}" "$*" >> "$EPR_LOG"\nexit 1\n')

        result = self.run_full()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.epr_calls(), ["bin status --tool epr --json"])
        self.assertNotIn("native-epr-bootstrap", self.node_log.read_text())
        self.assertIn("[device] epr is not usable here yet", result.stdout)

    def test_full_does_not_add_trust_when_the_lookup_itself_failed(self):
        result = self.run_full(extra={"GIT_GET_EXIT": "124"})

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.git_log.read_text().splitlines(), ["config --global --get-all safe.directory"])
        self.assertIn("[device] git trust NOT checked", result.stdout)

    def test_full_adds_trust_when_the_lookup_found_no_entry(self):
        result = self.run_full(extra={"GIT_GET_EXIT": "1"})

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("[device] git trust restored (safe.directory *)", result.stdout)

    def test_full_ignores_an_exported_errexit_and_exits_zero(self):
        result = self.run_full(extra={
            "SHELLOPTS": "errexit", "EPR_BIN": "/fixture/old/epr", "PREFLIGHT_EXIT": "3", "STEP_EXIT": "1",
        })

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("ignored for this run", result.stdout)
        self.assertEqual(self.epr_calls(), ["bin status --tool epr --json", "device arrive"])

    def test_full_says_when_arrival_fails(self):
        self.epr.write_text(
            '#!/bin/sh\nprintf \'%s|%s\\n\' "${EPR_BIN-<unset>}" "$*" >> "$EPR_LOG"\n'
            'case "$*" in "device arrive") exit 17 ;; esac\nexit 0\n'
        )

        result = self.run_full()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines()[-1], '[device] arrive failed; run "epr device arrive" to see why.')

    def test_hook_mode_ignores_an_inherited_mode_variable(self):
        self.epr.write_text('#!/bin/sh\nprintf \'%s|%s\\n\' "${mode-<unset>}" "$*" >> "$EPR_LOG"\nexit 0\n')

        result = self.run_full(args=(), extra={"mode": "workstation"})

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            self.epr_log.read_text().splitlines(),
            ["workstation|bin status --tool epr --json", "workstation|device arrive", "workstation|session open"],
        )


if __name__ == "__main__":
    unittest.main()
