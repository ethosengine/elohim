"""Replay one recorded landing against its checked-out source and pinned submodules.

python3 replay.py NUMBER HISTORICAL_CHECKOUT BASELINE_SELECTOR_CHECKOUT REVISED_SELECTOR_CHECKOUT
All three checkouts are read-only. NUMBER 31 is the separate incident.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def main(number, checkout, baseline, revised):
    landing = json.loads(Path(__file__).with_name("replay.json").read_text())["landings"][int(number) - 1]
    root = Path(checkout).resolve()

    def output(*args, cwd=root, **kwargs):
        return subprocess.check_output(args, cwd=cwd, text=True, **kwargs).strip()

    assert output("brit", "rev-parse", "HEAD") == landing["head"]
    assert output("brit", "merge-base", landing["base"], landing["head"]) == landing["base"]
    for path, pin in landing["pins"].items():
        assert output("brit", "rev-parse", "HEAD:" + path) == pin
        assert output("brit", "rev-parse", "HEAD", cwd=root / path) == pin
    paths = output("brit", "diff", "--name-only", landing["base"], landing["head"]).splitlines()
    assert paths == landing["paths"]
    raw = "\n".join(paths) + "\n"
    filtered = output("node", "genesis/orchestrator/ci-ignore.mjs", input=raw)
    early = all(
        p.startswith("elohim/sdk/domains/elohim-agent/") or
        p in ("elohim/sdk/domains/README.md", "elohim/sdk/schemas/scripts/test-elohim-agent-manifest.mjs")
        for p in filtered.splitlines()
    )
    args = ["--read-select-only"] if early else ["--changed-file-list", "--names", "--order", "cost", "--read-select-unfiltered"]
    with tempfile.NamedTemporaryFile(mode="w") as raw_file:
        raw_file.write(raw)
        raw_file.flush()
        for tree, mode in [(baseline, "shadow"), *((revised, m) for m in ("omitted", "off", "shadow", "add"))]:
            selector = Path(tree).resolve() / "genesis/orchestrator/gate-runner.mjs"
            env = dict(os.environ, GATE_ROOT=str(root), GATE_COMMIT=landing["head"],
                       GATE_CHANGED_FILES=raw_file.name, GATE_READ_SELECT_DETAIL="1")
            env.pop("GATE_READ_SELECT", None)
            if mode != "omitted":
                env["GATE_READ_SELECT"] = mode
            start = time.monotonic()
            # --read-select-only ends with `read-select-end N` since the follow-up; it is not a name.
            names = [n for n in output("node", selector, *args, input=raw if early else filtered, env=env).splitlines()
                     if not n.startswith("read-select-end ")]
            expected = landing["ordinary"] + (landing["added"] if mode == "add" else [])
            # Ordering uses the executing device's recorded costs.
            assert sorted(names) == sorted(expected), (mode, names, expected)
            print(mode, round(1000 * (time.monotonic() - start)), "ms", *names)


if __name__ == "__main__":
    main(*sys.argv[1:])
