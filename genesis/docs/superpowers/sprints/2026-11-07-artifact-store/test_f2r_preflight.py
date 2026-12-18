"""Offline negative controls. Synthetic receipts never enter a device ledger."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from f2r_storage import read_map
from f2r_preflight import below, check_draw, check_pair, check_tool, probe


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

    def test_link_map_checks_resolved_paths_and_required_operands(self):
        with TemporaryDirectory() as temp:
            base = Path(temp).resolve()
            floor, target, rustlib, scratch = (base / name for name in ("floor", "build", "rust", "scratch"))
            floor.mkdir()
            (floor / "libc.so").touch()
            (floor / "script.so").symlink_to(base / "host.so")
            (base / "host.so").touch()

            def check(lines):
                return read_map(lines, floor, target, rustlib, scratch, ["libc.so"])

            good = [f"LOAD {floor}/libc.so", f"LOAD {rustlib}/libstd.rlib",
                    f"LOAD {target}/libdep.rlib", f"LOAD {scratch}/symbols.o"]
            self.assertEqual(check(good), ["libc.so"])
            for extra in ("relative.so", base / "host.so", floor / "script.so", floor / "missing",
                          target / "libc.so", scratch / "libc.a", rustlib / "libgcc_s.so"):
                with self.subTest(extra=extra), self.assertRaises(ValueError):
                    check([*good, f"LOAD {extra}"])
            with self.assertRaisesRegex(ValueError, "incomplete"):
                check(good[1:])

    def test_unknown_floor(self):
        with self.assertRaisesRegex(ValueError, "sysroot CID"):
            probe(None, {"output": "different"}, {})

    def test_variant_draw_requires_independent_evidence(self):
        refs = dict(variantSet="set", suite="suite", proof="affirm", produce="produce",
                    requires="requirements", buildNote="build", use="use", bytes=9)
        expected = dict(requested="a", produced="b", family="family", peer="peer",
                        output="output", manifest="manifest", membership=refs)
        authority = dict(kind="variant", produce="produce", keyCid="b", requestedKey="a", variantSet="set", output="output")
        receipt = dict(**refs, keyCid="b", requestedKey="a", producer="peer", family="family",
                       fetchedFrom=["peer"], output="output", manifest="manifest", ark="permit",
                       authority=authority, bytesFetched=6, bytesCached=3, producerBuildMs=7, seconds=1)
        check_draw(receipt, **expected)
        copy = dict(conformanceCopy=True, authority=dict(kind="output", cid="output"),
                    output="output", manifest="manifest", fetchedFrom=["peer"],
                    installed="/conform", use="copy-use")
        pair = {**expected, "membership": dict(**refs, copyUse="copy-use", producerBuildMs=7)}
        draw = dict(receipt, installed="/draw")
        check_draw(draw, **pair, copy=copy)
        for change in [dict(conformanceCopy=True), dict(installed="/conform"), dict(producerBuildMs=8),
                       dict(authority={**authority, "produce": "other"})]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                check_draw({**draw, **change}, **pair, copy=copy)
        for change in [dict(conformanceCopy=False), dict(installed=1), dict(use="use"), dict(output="changed"),
                       dict(fetchedFrom=["other"]), dict(authority=authority)]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                check_draw(draw, **pair, copy={**copy, **change})
        for field in refs.keys() - {"bytes"}:
            with self.subTest(field=field), self.assertRaises(ValueError):
                check_draw({**receipt, field: "changed"}, **expected)
        for change in [dict(bytesFetched=0), dict(bytesCached=2), dict(ark="deny"),
                       dict(authority={**authority, "variantSet": "wrong"}), dict(seconds=None)]:
            with self.assertRaises(ValueError):
                check_draw({**receipt, **change}, **expected)

    def test_interrupted_reciprocal_pair_needs_recovery_and_four_distinct_uses(self):
        def leg(local, peer):
            refs = dict(variantSet="set", suite="suite", proof="affirm", produce="produce-" + peer,
                        requires="requirements", buildNote="build-" + peer, use="draw-" + local,
                        copyUse="copy-" + local, bytes=9, producerBuildMs=7)
            expected = dict(requested=local, produced=peer, family="family", peer=peer,
                            output="output", manifest="manifest", membership=refs)
            copy = dict(conformanceCopy=True, authority=dict(kind="output", cid="output"),
                        output="output", manifest="manifest", fetchedFrom=[peer],
                        installed="/conform", use=refs["copyUse"])
            authority = dict(kind="variant", produce=refs["produce"], keyCid=peer,
                             requestedKey=local, variantSet="set", output="output")
            draw = dict(**refs, keyCid=peer, requestedKey=local, producer=peer, family="family",
                        fetchedFrom=[peer], output="output", manifest="manifest", ark="permit",
                        authority=authority, bytesFetched=6, bytesCached=3, seconds=1, installed="/draw")
            return dict(expected=expected, copy=copy, draw=draw)

        a, b = leg("a", "b"), leg("b", "a")
        for change in [dict(bytesFetched=5), dict(ark="deny"), dict(output="corrupt"), dict(use=None)]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                check_pair(a, {**b, "draw": {**b["draw"], **change}})
        self.assertEqual(check_pair(a, b)["bytesFetched"], 12)
        with self.assertRaisesRegex(ValueError, "reciprocal"):
            check_pair(a, leg("b", "c"))
        b["copy"]["use"] = b["expected"]["membership"]["copyUse"] = a["draw"]["use"]
        with self.assertRaisesRegex(ValueError, "replayed"):
            check_pair(a, b)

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
