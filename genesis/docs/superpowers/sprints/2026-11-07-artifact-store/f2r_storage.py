"""Local storage build experiment. No artifact recording, admission or publication."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

from f2r_preflight import FLOOR, check_tool, probe, require

TRIPLE = "x86_64-unknown-linux-gnu"
TOOLCHAIN = "1.100.0"


def read_map(lines, floor, target, rustlib, scratch, required):
    """Check GNU BFD's LOAD records, including absolute linker-script operands."""
    used = set()
    for line in lines:
        if not line.startswith("LOAD "):
            continue
        path = Path(line[5:].strip())
        require(path.is_absolute(), f"relative link input: {path}")
        # rustc removes intermediate objects after the linker returns.
        actual = path.resolve()
        if actual.is_relative_to(floor):
            require(actual.is_file(), f"missing floor input: {path}")
            used.add(actual.relative_to(floor).as_posix())
        elif actual.is_relative_to(rustlib) and actual.suffix == ".rlib":
            continue
        elif actual.is_relative_to(target) and actual.suffix in (".o", ".rlib"):
            continue
        elif actual.is_relative_to(scratch) and actual.suffix == ".o":
            continue
        else:
            raise ValueError(f"unexpected link input: {path}")
    missing = set(required) - used
    require(used and not missing, f"incomplete link map: {sorted(missing)}")
    return sorted(used)


def storage(args):
    crate = Path.cwd() / "elohim/elohim-storage"
    require((crate / "Cargo.toml").is_file(), "run from the checkout root")
    commit = subprocess.check_output(["brit", "rev-parse", "HEAD"], text=True).strip()
    compiler = args.compiler.resolve(strict=True)
    cache = args.cache.resolve()
    command = ["epr", "artifact", "sysroot", "materialize", "--archive", args.archive,
               "--output", FLOOR, "--dest", cache, "--json"]
    materialized = json.loads(subprocess.check_output(command))
    root = Path(materialized["root"]).resolve(strict=True)
    require(root == cache / "sysroots" / FLOOR / "root", "wrong floor directory")
    diff = json.loads(args.diff.read_text())
    proof = probe(compiler, materialized, diff)
    check_tool("ld", Path("/usr/bin/ld.bfd"))
    flags = [arg.replace("$SYSROOT", str(root)) for arg in proof["flags"]]
    slot = subprocess.check_output(["cargo-pool", "key"], cwd=crate, text=True)
    target = Path(next(line[9:] for line in slot.splitlines() if line.startswith("slot_dev=")))
    require(target.is_absolute(), "no absolute pool slot")
    for path in (compiler, root, target):
        require(not any(c.isspace() or c == "," for c in str(path)), "unsafe flag path")
    rust = ['--cfg', 'getrandom_backend="custom"', '-Ctarget-cpu=x86-64-v2',
            '-Clink-arg=-fuse-ld=bfd', *['-Clink-arg=' + flag for flag in flags]]
    env = {name: os.environ[name] for name in ("HOME", "RUSTUP_HOME", "CARGO_HOME")}
    env.update(RUSTUP_TOOLCHAIN=TOOLCHAIN, PATH="/opt/rust/cargo/bin:/usr/local/bin:/usr/bin:/bin",
               LIBCLANG_PATH="/usr/lib64", CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS="1",
               CC_x86_64_unknown_linux_gnu=str(compiler), CFLAGS_x86_64_unknown_linux_gnu=" ".join(flags),
               CXXFLAGS_x86_64_unknown_linux_gnu=" ".join(flags),
               CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=str(compiler), RUSTFLAGS=" ".join(rust))
    rustlib = Path(subprocess.check_output(["rustc", "--print", "target-libdir", "--target", TRIPLE],
                                           env=env, text=True).strip()).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="f2r-storage-") as tmp:
        scratch = Path(tmp).resolve()
        env["TMPDIR"] = str(scratch)
        link_map = scratch / "storage.map"
        subprocess.run(["cargo", "rustc", "--locked", "--offline", "--bin", "elohim-storage",
                        "--features", "p2p p2p-iroh", "--profile", "dev", "--target", TRIPLE, "--",
                        f"-Clink-arg=-Wl,-Map,{link_map}"], env=env, cwd=crate, check=True)
        with link_map.open() as lines:
            inputs = read_map(lines, root, target.resolve(), rustlib, scratch, proof["linkInputs"]["-pie"])
    require(json.loads(subprocess.check_output(command)) == materialized, "floor changed")
    require(probe(compiler, materialized, diff) == proof, "compiler probes changed")
    require(subprocess.check_output(["brit", "rev-parse", "HEAD"], text=True).strip() == commit,
            "checkout moved during build")
    # The pool may be reused as soon as Cargo exits. Only the private map
    # belongs to this invocation. A later hash of the shared binary would not.
    return {"checkout": commit, "toolchain": TOOLCHAIN, "sysroot": FLOOR, "tools": proof["tools"],
            "target": TRIPLE, "flags": proof["flags"], "floorLoads": inputs,
            "scope": "local Cargo link experiment only, no native Produce, Use or ISA admission"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("compiler", "archive", "cache", "diff"):
        parser.add_argument("--" + key, required=True, type=Path)
    try:
        print(json.dumps(storage(parser.parse_args()), indent=2))
    except (ImportError, TypeError, KeyError, ValueError, OSError, subprocess.SubprocessError) as exc:
        parser.exit(1, f"storage experiment refused: {exc}\n")
