"""Offline negative controls. Synthetic receipts never enter a device ledger."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from f2r_preflight import below, check_draw, check_tool, probe


class Floor(unittest.TestCase):
    def test_host_link_and_changed_compiler(self):
        with TemporaryDirectory() as temp:
            root = Path(temp).resolve() / "floor"
            root.mkdir()
            changed = root.parent / "gcc"
            changed.write_bytes(b"changed")
            (root / "libc.so").symlink_to(changed)
            with self.assertRaisesRegex(ValueError, "host fallback"):
                below(root, root / "libc.so")
            with self.assertRaisesRegex(ValueError, "tool differs"):
                check_tool("gcc", changed)
            with self.assertRaises(FileNotFoundError):
                check_tool("gcc", root / "missing")

    def test_unknown_floor(self):
        with self.assertRaisesRegex(ValueError, "sysroot CID"):
            probe(None, {"output": "different"}, {})

    def test_reciprocal_selection(self):
        for local, remote in [("ethos", "shem"), ("shem", "ethos")]:
            expected = dict(requested=local, produced=remote, family="shared", peer=remote, output="out", manifest="m")
            receipt = dict(keyCid=remote, requestedKey=local, family="shared", output="out", manifest="m",
                           authority={"kind": "derivation", "keyCid": remote}, fetchedFrom=[remote])
            check_draw(receipt, **expected)
            for changed in [dict(family=None), dict(requestedKey=remote), dict(keyCid=local),
                            dict(output="other"), dict(authority={"kind": "derivation", "keyCid": local}),
                            dict(authority={"kind": "output", "keyCid": remote}),
                            dict(authority={"keyCid": remote}), dict(manifest="different"),
                            dict(fetchedFrom=[local]), dict(fetchedFrom=remote)]:
                with self.subTest(changed=changed), self.assertRaises(ValueError):
                    check_draw({**receipt, **changed}, **expected)
            with self.assertRaises(ValueError):
                check_draw(receipt, **{**expected, "requested": remote})


if __name__ == "__main__":
    unittest.main()
