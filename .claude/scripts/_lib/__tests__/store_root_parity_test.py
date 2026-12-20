"""The two Python readings of the device's flow-store checkout agree.

ci-harvest.py keeps its own `device_store_root` because the orchestrator-tree harvest suite runs
it in a copied view without `_lib/epr_meta.py` (genesis/orchestrator/gate-python.mjs). This test
holds it equal to `_lib.epr_meta.findings_root` on every shape of `.git` either reads. It runs in
place, where both files exist: the pre-push agentic-library-harnesses leg runs every
`_lib/__tests__/*_test.py` with `python3 <path>`. Do not rename it `ci_harvest_*_test.py`, which
gate-python.mjs routes into the harvest view.

Run: python3 .claude/scripts/_lib/__tests__/store_root_parity_test.py  (exit 0 = pass)"""
import importlib.util
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[4]
SCRATCH_PARENT = Path(tempfile.gettempdir()).resolve()
if SCRATCH_PARENT == ROOT or ROOT in SCRATCH_PARENT.parents:
    raise RuntimeError("REFUSED: set TMPDIR outside the tree")
sys.path.insert(0, str(ROOT / ".claude/scripts"))

from _lib.epr_meta import findings_root  # noqa: E402

# Loading the module defines functions and constants only; main() runs under __main__ alone.
spec = importlib.util.spec_from_file_location("ci_harvest_store_root", ROOT / ".claude/scripts/ci-harvest.py")
ci = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ci)


def linked(base, name, gitdir_text):
    """A linked checkout `base/name` whose `.git` file names `gitdir_text`."""
    checkout = base / name
    checkout.mkdir()
    (checkout / ".git").write_text(f"gitdir: {gitdir_text}\n")
    return checkout


class StoreRootParity(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(dir=SCRATCH_PARENT)
        self.addCleanup(self.tmp.cleanup)
        self.base = Path(self.tmp.name).resolve()
        self.main = self.base / "main"
        self.private = self.main / ".git" / "worktrees" / "wt"
        self.private.mkdir(parents=True)

    def agree(self, root, expected):
        native = str(findings_root(root))
        harvest = ci.device_store_root(str(root))
        self.assertEqual(harvest, native, f"device_store_root and findings_root differ for {root}")
        self.assertEqual(harvest, str(expected))

    def test_ordinary_checkout_keeps_itself(self):
        self.agree(self.main, self.main)

    def test_linked_worktree_with_relative_commondir_reaches_main(self):
        (self.private / "commondir").write_text("../..\n")
        self.agree(linked(self.base, "wt", self.private), self.main)

    def test_linked_worktree_with_absolute_gitdir_and_commondir_reaches_main(self):
        (self.private / "commondir").write_text(f"{self.main / '.git'}\n")
        self.agree(linked(self.base, "wt", str(self.private)), self.main)

    def test_linked_worktree_with_relative_gitdir_reaches_main(self):
        (self.private / "commondir").write_text("../..\n")
        self.agree(linked(self.base, "wt", "../main/.git/worktrees/wt"), self.main)

    def test_submodule_like_gitdir_without_commondir_keeps_itself(self):
        modules = self.main / ".git" / "modules" / "sub"
        modules.mkdir(parents=True)
        sub = linked(self.base, "sub", modules)
        self.agree(sub, sub)

    def test_non_git_directory_keeps_itself(self):
        plain = self.base / "plain"
        plain.mkdir()
        self.agree(plain, plain)

    def test_resolved_main_without_git_directory_keeps_itself(self):
        # commondir resolves to base/store, whose parent (base) holds no .git directory.
        private = self.base / "store" / "worktrees" / "wt"
        private.mkdir(parents=True)
        (private / "commondir").write_text("../..\n")
        orphan = linked(self.base, "orphan", private)
        self.agree(orphan, orphan)

    def test_git_file_naming_no_gitdir_keeps_itself(self):
        odd = self.base / "odd"
        odd.mkdir()
        (odd / ".git").write_text("not a gitdir line\n")
        self.agree(odd, odd)


if __name__ == "__main__":
    unittest.main()
