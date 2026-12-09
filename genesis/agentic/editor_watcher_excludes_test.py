#!/usr/bin/env python3
"""editor-watcher-excludes: the tracked exclusion list reaches the editor's workspace file.

Run: python3 -m unittest genesis/agentic/editor_watcher_excludes_test.py
"""
import contextlib
import importlib.machinery
import importlib.util
import io
import json
import os
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def load():
    path = str(HERE / "bin" / "editor-watcher-excludes")
    loader = importlib.machinery.SourceFileLoader("editor_watcher_excludes", path)
    spec = importlib.util.spec_from_loader("editor_watcher_excludes", loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


tool = load()
EXCLUDES = {".worktrees/**": True, "**/target/**": True}


class EditorWatcherExcludesTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.projects = Path(tmp.name)
        self.root = self.projects / "elohim"
        (self.root / ".vscode").mkdir(parents=True)
        self.settings = self.root / ".vscode" / "settings.json"
        self.settings.write_text(json.dumps({"files.watcherExclude": EXCLUDES, "other": 1}))
        self.workspace = self.projects / ".code-workspace"

    def run_tool(self, *extra):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = tool.main(["--root", str(self.root), *extra])
        return code, out.getvalue()

    def document(self):
        return json.loads(self.workspace.read_text())

    def test_an_existing_workspace_file_gains_the_list_and_keeps_everything_else(self):
        self.workspace.write_text(json.dumps({
            "folders": [{"name": "elohim", "path": "/projects/elohim"}, {"path": "/projects/other"}],
            "settings": {"editor.tabSize": 2, "files.watcherExclude": {"old/**": True}},
            "extensions": {"recommendations": ["x.y"]},
        }))
        code, _ = self.run_tool()
        self.assertEqual(code, 0)
        doc = self.document()
        self.assertEqual(doc["settings"]["files.watcherExclude"], EXCLUDES)
        self.assertEqual(doc["settings"]["editor.tabSize"], 2)
        self.assertEqual(len(doc["folders"]), 2)
        self.assertEqual(doc["extensions"], {"recommendations": ["x.y"]})

    def test_a_missing_workspace_file_is_written_with_the_checkout_as_its_one_folder(self):
        code, _ = self.run_tool()
        self.assertEqual(code, 0)
        doc = self.document()
        self.assertEqual(doc["folders"], [{"name": "elohim", "path": str(self.root)}])
        self.assertEqual(doc["settings"]["files.watcherExclude"], EXCLUDES)

    def test_a_second_run_writes_nothing(self):
        self.run_tool()
        before = os.stat(self.workspace).st_mtime_ns
        code, out = self.run_tool()
        self.assertEqual(code, 0)
        self.assertIn("already carries", out)
        self.assertEqual(os.stat(self.workspace).st_mtime_ns, before)

    def test_check_reports_a_missing_list_and_writes_nothing(self):
        self.workspace.write_text(json.dumps({"folders": [{"path": str(self.root)}]}))
        before = self.workspace.read_text()
        code, out = self.run_tool("--check")
        self.assertEqual(code, 1)
        self.assertIn("lacks the exclusions", out)
        self.assertEqual(self.workspace.read_text(), before)
        self.run_tool()
        self.assertEqual(self.run_tool("--check")[0], 0)

    def test_no_tracked_list_leaves_the_workspace_file_alone_and_exits_zero(self):
        self.settings.write_text(json.dumps({"other": 1}))
        self.workspace.write_text('{"folders": []}')
        code, _ = self.run_tool()
        self.assertEqual(code, 0)
        self.assertEqual(self.workspace.read_text(), '{"folders": []}')

    def test_an_unparsable_workspace_file_is_left_alone_and_does_not_fail_a_start(self):
        self.workspace.write_text("{not json")
        code, out = self.run_tool()
        self.assertEqual(code, 0)
        self.assertIn("left as it is", out)
        self.assertEqual(self.workspace.read_text(), "{not json")


if __name__ == "__main__":
    unittest.main()
