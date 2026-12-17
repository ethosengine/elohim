"""Rehearse the f664a1bfb storage floor before a Cargo build. Never publishes a verdict."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

FLOOR = "bafkr4ic3gyme6ajwr7ctshk4jbarcby7vss75fhviiugl477rv4weqbhxq"
SOURCE = "f664a1bfb4435d4ddd8203f6595632a5e868f1df"
METHOD = "bafyreihsvnlazoym4ppmudusrpmghocaelgy4c3b56o22xk3jgvt3sphzq"
SHEM_INPUT = "bafkr4idiucgxpd576v4sqslbido6uwrgliaslxu6iq2uzxpwd6migqyqpi"
PROBE_SET = "8a8135a4cc3b37326847059284c15669a9327673415543a357fe8f3f7dda7ba0"
TOOLS = {
    "gcc": "e0c67be333232e799dd868f67e79b56e0a0d798ba112ccec06bec2b2fd093c99",
    "cc1": "a876940040d47eb7ff294e6487fdd9a1c3ba5275c619d7095acfe9985c1eba65",
    "collect2": "d4c9b189ce7d1e7b31ecedc67df4b4e63d89b1c11e551f5f438eef34cbbb8041",
    "as": "31aa2e5f2e5e5ef56282d4ce10e2ba06c109503bfe68c7a414dd62297f3d968d",
    "ld": "2cf526b76b93dfef395029c8f5b3b3fa13696540bb5832ee0ddcc6dd1f29fae3",
}


def require(ok, why):
    if not ok:
        raise ValueError(why)


def check_tool(name, path):
    require(hashlib.sha256(path.read_bytes()).hexdigest() == TOOLS[name], "tool differs: " + name)


def below(root, path):
    resolved = path.resolve(strict=True)
    require(resolved.is_relative_to(root), f"host fallback: {path}")
    return resolved


def check_draw(draw, *, requested, produced, family, peer, output, manifest, membership=None, copy=None):
    """Check a family selection against the other device's independently supplied record."""
    require(isinstance(draw, dict), "draw receipt required")
    require(membership is None or isinstance(membership, dict), "invalid membership")
    require(requested and produced and requested != produced, "distinct keys required")
    require(family and draw.get("family") == family and draw.get("requestedKey") == requested,
            "missing or different family selection")
    require("conformanceCopy" not in draw, "a conformance copy cannot count as a draw")
    authority = draw.get("authority", {})
    require(isinstance(authority, dict), "invalid authority")
    if copy is not None:
        require(membership is not None, "copy requires independently verified membership")
        require(isinstance(copy, dict) and copy.get("conformanceCopy") is True
                and copy.get("authority") == {"kind": "output", "cid": output}
                and copy.get("output") == output and copy.get("manifest") == manifest
                and copy.get("fetchedFrom") == [peer], "wrong conformance copy")
        require(isinstance(copy.get("use"), str) and copy["use"] and copy["use"] == membership.get("copyUse")
                and copy["use"] != draw.get("use"), "missing or replayed conformance Use")
        require(all(isinstance(r.get("installed"), str) and r["installed"] for r in (copy, draw))
                and copy["installed"] != draw["installed"], "distinct destinations required")
        require(type(membership.get("producerBuildMs")) is int
                and membership["producerBuildMs"] == draw.get("producerBuildMs"),
                "duration differs from signed build")

    if membership is None:
        require(authority.get("kind") == "derivation", "derivation required")
    else:
        require(authority.get("kind") == "variant" and authority.get("requestedKey") == requested
                and authority.get("output") == output, "variant authority required")
        require(draw.get("producer") == peer and draw.get("fetchedFrom") == [peer], "wrong producer")
        for field in ("variantSet", "suite", "proof", "produce", "requires", "buildNote", "use"):
            require(isinstance(membership.get(field), str) and membership[field]
                    and draw.get(field) == membership[field], "missing or different " + field)
        require(authority.get("variantSet") == membership["variantSet"], "different authority set")
        require(authority.get("produce") == membership["produce"], "different authority Produce")
        require(draw.get("ark") == "permit", "missing Ark admission")
        for field in ("bytesFetched", "bytesCached", "producerBuildMs"):
            require(type(draw.get(field)) is int and draw[field] >= 0, "invalid " + field)
        require(draw["bytesFetched"] > 0 and draw["producerBuildMs"] > 0, "no transfer or build duration")
        require(type(membership.get("bytes")) is int
                and draw["bytesFetched"] + draw["bytesCached"] == membership["bytes"], "size mismatch")
        require(type(draw.get("seconds")) in (float, int) and 0 <= draw["seconds"] < float("inf"),
                "missing elapsed time")
    require(draw["keyCid"] == produced and draw["authority"]["keyCid"] == produced,
            "unexpected producer key")
    require(output and draw["output"] == output and manifest and draw["manifest"] == manifest, "unexpected artifact")
    require(peer and isinstance(draw["fetchedFrom"], list) and peer in draw["fetchedFrom"], "missing sibling source")


def check_pair(first, second):
    """Each leg includes independent expectations, the isolated copy and the final draw."""
    for leg in (first, second):
        require(isinstance(leg, dict) and isinstance(leg.get("expected"), dict)
                and isinstance(leg.get("copy"), dict), "missing independent references or copy")
        expected = leg["expected"]
        require(isinstance(expected.get("membership"), dict), "verified membership required")
        check_draw(leg["draw"], copy=leg["copy"], **expected)
    a, b = first["expected"], second["expected"]
    require(a["requested"] == b["produced"] and b["requested"] == a["produced"],
            "draws are not reciprocal")
    require(a["family"] == b["family"] and a["membership"]["suite"] == b["membership"]["suite"],
            "different family or suite")
    require(a["peer"] != b["peer"] and a["membership"]["produce"] != b["membership"]["produce"],
            "distinct producers required")
    require(len({leg[kind]["use"] for leg in (first, second) for kind in ("copy", "draw")}) == 4,
            "replayed Use")
    return {"scope": "reference comparison only", "bytesFetched": sum(
        leg["draw"]["bytesFetched"] for leg in (first, second))}


def probe(compiler, floor, diff):
    require(floor["output"] == FLOOR, "wrong sysroot CID")
    root = Path(floor["root"]).resolve(strict=True)
    require(root.name == "root" and root.parent.name == FLOOR, "unexpected materialization path")
    require(diff["b"]["input"] == SHEM_INPUT, "expected Shem as the second input")
    for side in ("a", "b"):
        require(diff[side]["commit"] == SOURCE and diff[side]["method"] == METHOD, "different source or method")
    expected = {item["label"]: item["b"]["line"].split("\t")[-1] for item in diff["inputs"]}
    require(hashlib.sha256(json.dumps(expected, sort_keys=True).encode()).hexdigest() == PROBE_SET,
            "expected the 14 recorded Shem probe rows")
    gcc = compiler.resolve(strict=True)
    check_tool("gcc", gcc)
    flags = [f"--sysroot={root}", f"-B{root}/usr/lib/gcc/x86_64-redhat-linux/14/",
             f"-B{root}/usr/lib64/", "-march=x86-64-v2"]
    import blake3

    probes = {}
    links = {}
    with tempfile.TemporaryDirectory(prefix="f2r-") as work:
        def run(*args, data=b""):
            return subprocess.check_output([gcc, *args], cwd=work, input=data, timeout=30,
                                           env={"PATH": "/usr/bin", "LC_ALL": "C", "TMPDIR": work})

        check_tool("cc1", Path(run("-print-prog-name=cc1").decode().strip()))
        for name in ("cc1", "collect2", "as", "ld"):
            program = Path(run(*flags, "-print-prog-name=" + name).decode().strip())
            check_tool(name, program if program.is_absolute() else Path("/usr/bin") / program)
        for item in diff["inputs"]:
            label, _, expected = item["b"]["line"].split("\t")
            require(label == item["label"] and label not in probes, "duplicate or changed input")
            if label == "tool:link-driver":
                data = run("--version")
            elif label == "tool:link-driver:target":
                data = b"\n".join(sorted(run("-E", "-dM", "-x", "c", "-").splitlines()))
            else:
                require(label.startswith("link:"), "unrecognized difference: " + label)
                operand, nested, absolute = label[5:].partition(">")
                path = (root / absolute.lstrip("/") if nested else
                        Path(run(*flags, "-print-file-name=" + operand).decode().strip()))
                data = below(root, path).read_bytes()
            digest = bytes([1, 85, 30, 32]) + blake3.blake3(data).digest()
            actual = "b" + base64.b32encode(digest).decode().lower().rstrip("=")
            require(actual == expected, "input differs: " + label)
            probes[label] = actual
        require(len(probes) == 14 and {"tool:link-driver", "tool:link-driver:target"} <= probes.keys(),
                "incomplete compiler comparison")
        for mode in ("-pie", "-no-pie"):
            trace = run(*flags, mode, "-Wl,-t", "-o", "sample", "-x", "c", "-", "-lm",
                        data=b"int main(void){return 0;}").decode().splitlines()
            paths = set()
            for line in trace:
                path = Path(line)
                if path.parent == Path(work) and path.suffix == ".o":
                    continue
                paths.add(str(below(root, path).relative_to(root)))
            require(paths, "empty linker trace")
            links[mode] = sorted(paths)
    return {"source": SOURCE, "method": METHOD, "sysroot": FLOOR, "tools": TOOLS,
            "flags": [arg.replace(str(root), "$SYSROOT") for arg in flags],
            "probes": probes, "linkInputs": links, "scope": "C probes only, no Cargo build or admission"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    verify = sub.add_parser("draw", help="check one family fetch against the producer receipt")
    verify.add_argument("receipt", type=Path)
    for name in ("requested", "produced", "family", "peer", "output", "manifest"):
        verify.add_argument("--" + name, required=True)
    verify.add_argument("--membership", type=Path, help="independently verified K7 references")
    verify.add_argument("--copy", type=Path, help="check the preceding isolated conformance copy")
    pair = sub.add_parser("pair", help="compare two independently verified reciprocal K7 legs")
    pair.add_argument("legs", nargs=2, type=Path)
    build = sub.add_parser("probe", help="check the shared compiler and link inputs")
    build.add_argument("--compiler", type=Path, required=True)
    build.add_argument("--floor", type=Path, required=True)
    build.add_argument("--diff", type=Path, required=True)
    args = parser.parse_args()
    try:
        if args.action == "pair":
            report = check_pair(*(json.loads(path.read_text()) for path in args.legs))
        elif args.action == "draw":
            draw = json.loads(args.receipt.read_text())
            check_draw(draw, requested=args.requested, produced=args.produced, family=args.family,
                       peer=args.peer, output=args.output, manifest=args.manifest,
                       membership=json.loads(args.membership.read_text()) if args.membership else None,
                       copy=json.loads(args.copy.read_text()) if args.copy else None)
            report = {"selection": "family", "key": draw["keyCid"], "output": draw["output"],
                      "scope": "selection only, verify Ark admission and native Use separately"}
        else:
            report = probe(args.compiler, json.loads(args.floor.read_text()), json.loads(args.diff.read_text()))
    except (ImportError, TypeError, KeyError, ValueError, OSError, subprocess.SubprocessError) as error:
        parser.exit(1, f"preflight refused: {error}\n")
    print(json.dumps(report, indent=2))
