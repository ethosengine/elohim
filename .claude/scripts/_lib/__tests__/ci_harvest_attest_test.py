"""S2d′: device attestations, independent observation retries, and bounded reach-back."""
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[4]
SCRATCH_PARENT = Path(tempfile.gettempdir()).resolve()
if SCRATCH_PARENT == ROOT or ROOT in SCRATCH_PARENT.parents:
    raise RuntimeError("REFUSED: set TMPDIR outside the tree")
spec = importlib.util.spec_from_file_location("ci_harvest", ROOT / ".claude/scripts/ci-harvest.py")
ci = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ci)
SHA = "e67c6cef8a53" + "a" * 28
GRAPH = {"commitSha": SHA, "buildNumber": 2175, "results": {
    "elohim-edge": {"buildNumber": 1756, "result": "SUCCESS", "url": "https://jenkins/1756/", "duration": 10}}}


def completed(numbers=(2175,)):
    return {"completed": [(n, "SUCCESS") for n in numbers]}


def rendered(out, hook=False):
    return ci.render([], [], [], [], [], hook, waves=out)


class HarvestTests(unittest.TestCase):
    def setUp(self):
        self.real_get_json = ci.get_json
        self.tmp = tempfile.TemporaryDirectory(dir=SCRATCH_PARENT)
        self.addCleanup(self.tmp.cleanup)
        self.cursor = {"jobs": {}}
        self.calls = []
        self.graph_reads = []
        self.offer = {"minted": "yes", "state": "active", "offer": "bafyreioffer"}
        self.attestation = {"commit": SHA, "written": [{"pipeline": "elohim-edge", "step": "ci:elohim-edge", "kind": "tree"}], "deferred": []}
        self.outcome = {"build": 1756, "basis": "graph", "process": "bafyprocess", "appended": 21, "present": 0}
        self.observe_exit = 0
        self.observe_stderr = ""
        self.graph = GRAPH
        for target, kwargs in [
            ("brit_build_ref_bin", {"return_value": "/stub/brit"}),
            ("jenkins_bridge_bin", {"return_value": "/stub/bridge"}),
            ("get_json", {"side_effect": self.get_graph}),
            ("_get_describe", {"return_value": {"id": "1756", "status": "SUCCESS", "stages": []}}),
            ("subprocess.run", {"side_effect": self.run_command}),
            ("CURSOR_PATH", {"new": str(Path(self.tmp.name) / "cursor.json")}),
        ]:
            p = patch.object(ci, target, **kwargs) if "." not in target else patch.object(ci.subprocess, "run", **kwargs)
            value = p.start()
            self.addCleanup(p.stop)
            if target == "_get_describe":
                self.describe = value

    def get_graph(self, path):
        self.graph_reads.append(path)
        return {**self.graph, "buildNumber": int(path.split("/artifact/")[0].split("/")[-1])} if self.graph else self.graph

    def run_command(self, args, **kwargs):
        self.calls.append(args)
        if args[0] == "node":
            self.assertEqual(args[1:3], [ci.BRIT_ATTEST, "--json"])
            self.assertEqual(json.loads(Path(args[3]).read_text())["results"], self.graph["results"])
            self.assertEqual(kwargs["env"]["REPO_ROOT"], ci.PROJECT)
            self.assertEqual(kwargs["env"]["BRIT_BUILD_REF_BIN"], "/stub/brit")
            return subprocess.CompletedProcess(args, 0, json.dumps(self.attestation), "")
        if args[1:3] == ["offer", "status"]:
            return subprocess.CompletedProcess(args, 0, json.dumps(self.offer), "")
        self.assertEqual(args[1], "observe")
        self.assertEqual(args[args.index("--offer") + 1], ci.OFFER_PATH)
        self.assertEqual(json.loads(Path(args[args.index("--graph") + 1]).read_text())["results"], self.graph["results"])
        return subprocess.CompletedProcess(args, self.observe_exit, json.dumps(self.outcome), self.observe_stderr)

    def count(self, word):
        return sum(word in call for call in self.calls)

    def test_candidates_oldest_first_capped(self):
        self.offer = {"minted": "no", "offer": "bafyreioffer"}
        self.cursor["attested"] = {"2173": SHA[:12]}
        result = ci.attest_waves(completed(range(2161, 2176)), self.cursor)
        self.assertEqual(result["attested"], list(range(2161, 2171)))
        self.assertEqual(len(self.graph_reads), 10)
        self.assertIn("4 wave(s) waiting", rendered(result))
        self.assertEqual(self.count("status"), 1)

    def test_tree_record_memoises_and_only_system_message_changes(self):
        out = ci.attest_waves(completed(), self.cursor)
        self.assertEqual(self.cursor["attested"]["2175"], SHA[:12])
        self.assertEqual(out["attested"], [2175])
        hook = json.loads(rendered(out, True))
        self.assertIn("attested 1 wave(s) (#2175…#2175)", hook["systemMessage"])
        self.assertEqual(hook["hookSpecificOutput"]["additionalContext"], "")

    def test_deferred_attestation_does_not_memoise(self):
        self.attestation["deferred"] = [{"why": f"commit {SHA} not in this clone"}]
        out = ci.attest_waves(completed(), self.cursor)
        self.assertEqual(self.cursor["attested"], {})
        self.assertIn(f"commit {SHA} not in this clone", rendered(out))

    def test_offer_gate_once_no_wfapi_unminted_or_proposed(self):
        for offer in [{"minted": "no", "offer": "bafyreioffer"},
                      {"minted": "yes", "state": "proposed", "offer": "bafyreioffer", "missing": "distinct Steward verdict"}]:
            with self.subTest(offer=offer):
                self.calls.clear()
                self.offer = offer
                out = ci.attest_waves(completed([2174, 2175]), {})
                self.assertEqual(self.count("status"), 1)
                self.assertEqual(self.count("node"), 2)
                self.describe.assert_not_called()
                self.assertEqual(self.count("observe"), 0)
                self.assertEqual(out["observed"], [])
                self.assertIn("observe deferred: offer bafyreioffer", rendered(out))
                if offer["minted"] == "no":
                    self.assertIn("unminted — jenkins-bridge offer mint", rendered(out))
                else:
                    self.assertIn(offer["missing"], rendered(out))

    def test_a_linked_worktree_hands_the_bridge_its_main_checkout(self):
        # Placement design 2026-11-23 §2.3: the bridge's --root names its flow store, the
        # device's one store under the main checkout.
        base = Path(self.tmp.name)
        main, linked = base / "main", base / "wt"
        private = main / ".git" / "worktrees" / "wt"
        private.mkdir(parents=True)
        (private / "commondir").write_text("../..\n")
        linked.mkdir()
        (linked / ".git").write_text(f"gitdir: {private}\n")
        env = {k: v for k, v in os.environ.items() if k != "JENKINS_BRIDGE_ROOT"}
        with patch.dict(os.environ, env, clear=True), patch.object(ci, "PROJECT", str(linked)):
            ci.attest_waves(completed([2175]), {})
        roots = [call[call.index("--root") + 1] for call in self.calls if "--root" in call]
        self.assertTrue(roots)
        self.assertEqual(set(roots), {str(main.resolve())})

    def test_observe_once_memo_and_cleared_memo_replay_is_present(self):
        out = ci.attest_waves(completed(), self.cursor)
        self.assertEqual(self.cursor["observed"]["2175"], {"edge": 1756, "process": "bafyprocess", "appended": 21, "present": 0})
        self.assertIn("observed edge #1756 (+21/=0) bafyprocess", rendered(out))
        self.calls.clear()
        ci.attest_waves(completed(), self.cursor)
        self.assertEqual(self.count("observe"), 0)
        self.assertEqual(self.count("node"), 0)
        self.cursor["observed"] = {}
        self.outcome.update(appended=0, present=21)
        out = ci.attest_waves(completed(), self.cursor)
        self.assertEqual(self.count("observe"), 1)
        self.assertEqual(self.count("node"), 0)
        self.assertIn("+0/=21", rendered(out))

    def test_missing_edges_do_not_starve_later_observation_debt(self):
        self.cursor["attested"] = {str(n): SHA[:12] for n in range(2161, 2176)}
        def graph_at(path):
            n = int(path.split("/artifact/")[0].split("/")[-1])
            return {**GRAPH, "buildNumber": n, "results": {}} if n < 2175 else GRAPH
        with patch.object(ci, "get_json", side_effect=graph_at):
            out = ci.attest_waves(completed(range(2161, 2176)), self.cursor)
        self.assertEqual(self.count("node"), 0)
        self.assertEqual(self.count("observe"), 1)
        self.assertEqual(out["observed"][0]["edge"], 1756)

    def test_unminted_then_active_retries_already_attested_wave(self):
        self.offer = {"minted": "no", "offer": "bafyreioffer"}
        ci.attest_waves(completed(), self.cursor)
        self.offer = {"minted": "yes", "state": "active"}
        self.calls.clear()
        out = ci.attest_waves(completed(), self.cursor)
        self.assertEqual(self.count("node"), 0)
        self.assertEqual(self.count("observe"), 1)
        self.assertEqual(len(out["observed"]), 1)

    def test_exit_65_retried_exit_3_and_74_verbatim(self):
        self.observe_exit = 65
        self.observe_stderr = "build is IN_PROGRESS"
        out = ci.attest_waves(completed(), self.cursor)
        self.assertEqual(self.cursor["observed"], {})
        self.assertNotIn("observe deferred: offer", rendered(out))
        self.observe_exit = 3
        self.observe_stderr = "the network has not projected recipe edge-pipeline@1 — run epr flow project first"
        out = ci.attest_waves(completed(), self.cursor)
        self.assertEqual(self.count("observe"), 2)
        self.assertIn(self.observe_stderr, out["deferred"])
        self.observe_exit = 74
        self.observe_stderr = "store unavailable"
        out = ci.attest_waves(completed(), self.cursor)
        self.assertIn("store unavailable", out["deferred"])
        self.assertEqual(self.cursor["observed"], {})

    def test_queued_or_missing_edge_build_observes_nothing(self):
        for edge in [{"result": "NOT_DISPATCHED"}, {"result": "DISPATCHED", "buildNumber": None}]:
            self.graph = {**GRAPH, "results": {"elohim-edge": edge}}
            out = ci.attest_waves(completed(), {})
            self.assertEqual(out["attested"], [2175])
        self.describe.assert_not_called()
        self.assertEqual(self.count("observe"), 0)

    def test_no_brit_hook_json_well_formed(self):
        job = {**completed(), "job": ci.ATTEST_JOB, "urgent": None, "last": 2175, "builds_seen": []}
        with patch.object(ci, "brit_build_ref_bin", return_value=None), \
             patch.object(ci, "harvest_job", return_value=job), \
             patch.object(ci, "load_cursor", return_value=self.cursor), \
             patch.object(ci, "load_taxonomy", return_value={}), \
             patch.object(ci, "reconcile", return_value=([], [], [], [])):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                ci.run_harvest([ci.ATTEST_JOB], as_hook=True)
            hook = json.loads(output.getvalue())
            self.assertIn("brit-build-ref absent", hook["systemMessage"])
            self.assertEqual(self.count("node"), 0)

    def test_wait_removed(self):
        with patch.object(sys, "argv", ["ci-harvest.py", "--wait", "elohim"]), contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as raised:
                ci.main()
        self.assertEqual(raised.exception.code, 2)
        self.assertFalse(hasattr(ci, "wait_mode"))

    def test_attest_reaches_past_memo_and_window(self):
        self.cursor.update(attested={"2150": SHA[:12]}, observed={"2150": self.outcome})
        with patch.object(sys, "argv", ["ci-harvest.py", "--attest", "2150"]), \
             patch.object(ci, "load_cursor", return_value=self.cursor), contextlib.redirect_stdout(io.StringIO()):
            ci.main()
        self.assertEqual(self.count("node"), 1)
        self.assertEqual(len(self.graph_reads), 1)
        self.assertIn("/2150/artifact/", self.graph_reads[0])

    def harvest_branch(self, *argv):
        output = io.StringIO()
        with patch.object(sys, "argv", ["ci-harvest.py", *argv]), \
             contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            with self.assertRaises(SystemExit) as raised:
                ci.main()
        return raised.exception.code, output.getvalue()

    def test_a_feature_run_lands_its_edge_observation_and_leaves_dev_state_alone(self):
        ci.write_cursor({"jobs": {"a": 4}, "attested": {"1": "dev"}})
        before = Path(ci.CURSOR_PATH).read_bytes()
        edge = {**GRAPH["results"]["elohim-edge"], "sponsoredGate": {"receipt": "{}", "branch": "PR-219"}}
        self.graph = {**GRAPH, "branch": "PR-219", "results": {"elohim-edge": edge}}
        served = {**self.graph, "executionOrder": ["elohim", "elohim-edge"],
                  "results": {"elohim": {"result": "SUCCESS", "buildNumber": 3}, "elohim-edge": edge}, "buildNumber": 1}
        with patch.object(ci, "get_json", side_effect=lambda path: self.graph_reads.append(path) or served), \
             patch.object(ci, "write_cursor") as write, patch.object(ci, "load_cursor") as load:
            code, output = self.harvest_branch("--attest", "1", "--branch", "PR-219")
        self.assertEqual(code, 0, output)
        self.assertEqual(self.graph_reads, ["/job/elohim-orchestrator/job/PR-219/1/artifact/actual-build-graph.json"])
        # run_command asserts that the writer was handed the Edge result and no other.
        self.assertEqual((self.count("node"), self.count("status"), self.count("observe")), (1, 0, 0))
        write.assert_not_called()
        load.assert_not_called()
        self.assertEqual(Path(ci.CURSOR_PATH).read_bytes(), before)

    def test_a_feature_run_without_an_observation_or_of_another_branch_writes_nothing(self):
        for graph, why in [({**GRAPH, "branch": "PR-219"}, "holds no gate observation"),
                           ({**GRAPH, "branch": "dev"}, "names branch dev, not PR-219")]:
            self.graph = graph
            code, output = self.harvest_branch("--attest", "1", "--branch", "PR-219")
            self.assertEqual((code, self.calls), (1, []), output)
            self.assertIn(why, output)

    def test_branch_is_refused_for_dev_main_hook_or_a_plain_harvest(self):
        for argv in [("--branch", "PR-1"), ("--attest", "1", "--branch", "dev"), ("--attest", "1", "--branch", "main"),
                     ("--attest", "1", "--branch", "a b")]:
            code, output = self.harvest_branch(*argv)
            self.assertEqual(code, 2, output)
        self.assertEqual(self.graph_reads, [])

    def test_a_slash_in_a_feature_branch_is_quoted_twice(self):
        ci.attest_waves(completed([1]), {}, force=True, branch="land/x")
        self.assertIn("/job/land%252Fx/1/", self.graph_reads[0])

    def test_missing_bridge_defers_but_attests(self):
        with patch.object(ci, "jenkins_bridge_bin", return_value=None):
            out = ci.attest_waves(completed(), self.cursor)
        self.assertIn("observe deferred: jenkins-bridge not on PATH", rendered(out))
        self.assertIn("just gate jenkins-bridge", rendered(out))
        self.assertEqual(out["attested"], [2175])
        self.describe.assert_not_called()

    def test_unreadable_graph_not_memoised(self):
        self.graph = None
        out = ci.attest_waves(completed(), self.cursor)
        self.assertIn("#2175: graph unreadable", out["deferred"])
        self.assertEqual(self.cursor["attested"], {})

    def test_failed_node_and_budget_timeout_are_deferred(self):
        with patch.object(ci.subprocess, "run", side_effect=subprocess.TimeoutExpired("node", 60)):
            out = ci.attest_waves(completed(), self.cursor)
        self.assertEqual(self.cursor["attested"], {})
        self.assertTrue(out["deferred"])

    def test_invalid_graphs_are_isolated_and_never_memoised(self):
        corruptions = [{"commitSha": None}, {"commitSha": "HEAD"}, {"buildNumber": "no"},
                       {"results": None}, {"results": []}, {"results": {"edge": None}},
                       {"results": {"edge": {}}}, {"results": {"edge": {"result": "SUCCESS", "duration": "no"}}},
                       {"results": {"edge": {"result": "SUCCESS", "closure": []}}}]
        for corrupt in corruptions:
            with self.subTest(corrupt=corrupt):
                self.calls.clear()
                def graph_at(path):
                    n = int(path.split("/artifact/")[0].split("/")[-1])
                    return {**GRAPH, "buildNumber": n, **(corrupt if n == 2174 else {})}
                cursor = {}
                with patch.object(ci, "get_json", side_effect=graph_at):
                    out = ci.attest_waves(completed([2174, 2175]), cursor)
                self.assertEqual(out["attested"], [2175])
                self.assertNotIn("2174", cursor["attested"])
                self.assertTrue(any("#2174: invalid" in why for why in out["deferred"]))
                self.assertEqual(self.count("node"), 1)

    def test_cursor_merges_under_lock_with_unique_temporary_files(self):
        ci.write_cursor({"jobs": {"a": 4}, "attested": {"1": "first"}, "recent": {"a": ["SUCCESS"]}})
        stale = {"jobs": {"a": 2, "b": 3}, "attested": {"2": "second"}, "observed": {"1": {"process": "p"}}, "recent": {"a": ["FAILURE"]}}
        real_replace = os.replace
        temps = []
        def replace(src, dest):
            temps.append(src)
            with open(ci.CURSOR_PATH + ".lock", "a") as competing:
                with self.assertRaises(BlockingIOError):
                    ci.fcntl.flock(competing, ci.fcntl.LOCK_EX | ci.fcntl.LOCK_NB)
            real_replace(src, dest)
        with patch.object(ci.os, "replace", side_effect=replace):
            ci.write_cursor(stale)
            ci.write_cursor(stale)
        saved = ci.load_cursor()
        self.assertEqual(saved["attested"], {"1": "first", "2": "second"})
        self.assertEqual(saved["jobs"], {"a": 4, "b": 3})
        self.assertEqual(saved["recent"]["a"], ["SUCCESS"])
        self.assertEqual(len(set(temps)), 2)
        self.assertTrue(all(Path(t).parent == Path(ci.CURSOR_PATH).parent for t in temps))
        self.assertTrue(all(not Path(t).exists() for t in temps))

    def test_hook_cursor_lock_is_nonblocking_and_does_not_replace_busy_state(self):
        ci.write_cursor({"jobs": {"a": 1}})
        with open(ci.CURSOR_PATH + ".lock", "a") as held:
            ci.fcntl.flock(held, ci.fcntl.LOCK_EX)
            with patch.object(ci, "HOOK_DEADLINE", ci.time.monotonic() + 75):
                with self.assertRaises(BlockingIOError):
                    ci.write_cursor({"jobs": {"a": 2}})
        self.assertEqual(ci.load_cursor()["jobs"]["a"], 1)

    def test_network_and_emitter_use_the_remaining_hook_budget(self):
        clock = [60.0]
        response = unittest.mock.MagicMock()
        response.__enter__.return_value.read.return_value = b'{}'
        with patch.object(ci, "HOOK_DEADLINE", 75), patch.object(ci.time, "monotonic", side_effect=lambda: clock[0]), \
             patch.object(ci.urllib.request, "urlopen", return_value=response) as read:
            self.assertEqual(self.real_get_json("/fixture"), {})
            self.assertEqual(read.call_args.kwargs["timeout"], 5)
            clock[0] = 65
            with self.assertRaises(TimeoutError):
                self.real_get_json("/fixture")
            self.assertEqual(read.call_count, 1)
        series = {"pipelines": []}
        calls = []
        def run(args, **kwargs):
            calls.append(kwargs)
            if args[0] == "node":
                clock[0] += 2
                return subprocess.CompletedProcess(args, 0, json.dumps(series), "")
            clock[0] += kwargs["timeout"]
            raise subprocess.TimeoutExpired(args, kwargs["timeout"])
        clock[0] = 60
        with patch.object(ci, "HOOK_DEADLINE", 75), patch.object(ci.time, "monotonic", side_effect=lambda: clock[0]), \
             patch.object(ci.subprocess, "run", side_effect=run), \
             patch.object(ci, "delivery_folds", return_value=[("stage-wallclock@1", 20, "fixture")]):
            self.assertEqual(ci.record_delivery_measures(), [])
        self.assertEqual([c["timeout"] for c in calls], [5, 3])
        self.assertEqual(clock[0], 65)

    def test_python_fixtures_refuse_scratch_symlink_into_worktree(self):
        link = Path(self.tmp.name) / "in-tree"
        link.symlink_to(ROOT, target_is_directory=True)
        # subprocess.run is mocked for harvest calls; use Popen for this isolated refusal.
        for name in ("attest", "stage_budget", "no_measure"):
            with subprocess.Popen([sys.executable, str(ROOT / f".claude/scripts/_lib/__tests__/ci_harvest_{name}_test.py")],
                                  env={**os.environ, "TMPDIR": str(link)}, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
                stdout, stderr = child.communicate(timeout=5)
                self.assertNotEqual(child.returncode, 0)
                self.assertIn(b"REFUSED: set TMPDIR outside the tree", stdout + stderr)

    def test_one_virtual_deadline_harvest_attest_delivery_persist_render(self):
        # Exercise main -> harvest -> actual attest wrapper -> actual delivery wrapper
        # -> real cursor merge/replace -> render. Every slow subprocess obeys its timeout.
        for exhaust in ("harvest", "attest", "delivery"):
            with self.subTest(exhaust=exhaust):
                now = [0.0]
                phases = []
                def advance(seconds):
                    now[0] += seconds
                def harvest(job, cursor, taxonomy):
                    phases.append("harvest")
                    advance(12)
                    if exhaust == "harvest":
                        advance(ci.remaining(100))
                        raise TimeoutError("hook budget exhausted")
                    return {"job": job, "new": [], "green": 2175, "urgent": None, "last": 2175,
                            "builds_seen": [2175], "sequence": [(2175, "SUCCESS")], **completed()}
                def subprocess_run(args, **kwargs):
                    phase = "delivery" if ci.DELIVERY_SERIES in args else "attest"
                    phases.append(phase)
                    cost = 100 if phase == exhaust else 3
                    advance(min(cost, kwargs["timeout"]))
                    if cost > kwargs["timeout"]:
                        raise subprocess.TimeoutExpired(args, kwargs["timeout"])
                    return self.run_command(args, **kwargs)
                real_render = ci.render
                def render(*args, **kwargs):
                    phases.append("render")
                    advance(3)
                    return real_render(*args, **kwargs)
                cursor_path = str(Path(self.tmp.name) / (exhaust + ".json"))
                with patch.object(ci.time, "monotonic", side_effect=lambda: now[0]), \
                     patch.object(ci, "HOOK_DEADLINE", None), \
                     patch.object(ci.signal, "signal"), patch.object(ci.signal, "setitimer"), \
                     patch.dict(os.environ, {"HOOK_BUDGET_S": "75"}), \
                     patch.object(sys, "argv", ["ci-harvest.py", "--hook", "--jobs", ci.ATTEST_JOB + "," + ci.DELIVERY_JOB]), \
                     patch.object(ci, "CURSOR_PATH", cursor_path), \
                     patch.object(ci, "LEDGER_PATH", str(Path(self.tmp.name) / (exhaust + ".jsonl"))), \
                     patch.object(ci, "load_taxonomy", return_value={}), \
                     patch.object(ci, "harvest_job", side_effect=harvest), \
                     patch.object(ci.subprocess, "run", side_effect=subprocess_run), \
                     patch.object(ci, "render", side_effect=render), contextlib.redirect_stdout(io.StringIO()):
                    self.assertEqual(ci.main(), 0)
                self.assertLessEqual(now[0], 75)
                self.assertTrue(Path(cursor_path).exists(), "cursor persists even after budget exhaustion")
                self.assertEqual(phases[-1], "render")
                if exhaust == "harvest":
                    self.assertNotIn("attest", phases)
                    self.assertNotIn("delivery", phases)
                elif exhaust == "attest":
                    self.assertIn("attest", phases)
                    self.assertNotIn("delivery", phases)
                else:
                    self.assertIn("attest", phases)
                    self.assertIn("delivery", phases)
                    self.assertIn("2175", json.loads(Path(cursor_path).read_text())["attested"])


class BinaryResolutionTests(unittest.TestCase):
    def test_stale_pool_is_not_used_fresh_pool_is(self):
        with tempfile.TemporaryDirectory(dir=SCRATCH_PARENT) as tmp, patch.dict(os.environ, {"CARGO_POOL_ROOT": tmp}, clear=True), \
             patch.object(ci.shutil, "which", return_value=None), \
             patch.object(ci.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "200", "")) as git:
            path = Path(tmp) / "family/dev/jenkins-bridge/dev/debug/jenkins-bridge"
            path.parent.mkdir(parents=True)
            path.touch()
            os.utime(path, (100, 100))
            self.assertIsNone(ci.jenkins_bridge_bin())
            git.assert_called_once()
            os.utime(path, (201, 201))
            self.assertEqual(ci.jenkins_bridge_bin(), str(path))

    def test_environment_then_path(self):
        with patch.dict(os.environ, {"JENKINS_BRIDGE_BIN": "/explicit/bridge", "BRIT_BUILD_REF_BIN": "/explicit/brit"}), \
             patch.object(ci.shutil, "which", return_value="/path/tool"):
            self.assertEqual(ci.jenkins_bridge_bin(), "/explicit/bridge")
            self.assertEqual(ci.brit_build_ref_bin(), "/explicit/brit")
        with patch.dict(os.environ, {}, clear=True), patch.object(ci.shutil, "which", return_value="/path/tool"):
            self.assertEqual(ci.jenkins_bridge_bin(), "/path/tool")
            self.assertEqual(ci.brit_build_ref_bin(), "/path/tool")


if __name__ == "__main__":
    unittest.main(verbosity=2)
