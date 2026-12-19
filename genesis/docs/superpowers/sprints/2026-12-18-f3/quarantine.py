"""Run with an absolute Brit binary path. Only the disposable receiver owns cleanup."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import uuid


def check(binary):
    with tempfile.TemporaryDirectory(prefix="f3-quarantine-") as directory:
        root = Path(directory)
        env = dict(PATH=os.environ["PATH"], HOME=directory, GIT_CONFIG_NOSYSTEM="1")
        sender = root / "sender.git"
        tips = json.loads(subprocess.check_output(
            ["bash", Path(__file__).with_name("fixture.sh"), str(uuid.uuid4()), sender], env=env))
        receiver = root / "peer.git"
        ref = "refs/heads/fixture-01"
        # Seed only the base and empty tree.
        for part in ("hooks", "objects", "refs/heads"):
            (receiver / part).mkdir(parents=True)
        for part in ("HEAD", "config"):
            shutil.copy(sender / part, receiver / part)
        for oid in (tips["base"], "4b825dc642cb6eb9a060e54bf8d69288fbee4904"):
            obj = Path("objects") / oid[:2] / oid[2:]
            (receiver / obj.parent).mkdir(exist_ok=True)
            shutil.copy(sender / obj, receiver / obj)
        (receiver / ref).write_text(tips["base"] + "\n")
        hook = receiver / "hooks/pre-receive"
        hook.write_text("#!/bin/sh\ncat >/dev/null\nexit 1\n")
        hook.chmod(0o700)
        command = [binary, "-C", sender, "push", "--ff-only",
                   "--force-with-lease=" + ref + ":" + tips["base"], receiver, "refs/heads/left:" + ref]
        for _ in range(3):
            result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=15)
            if not result.returncode or "pre-receive hook declined" not in result.stderr:
                raise RuntimeError(result.stderr)
            if (receiver / ref).read_text().strip() != tips["base"]:
                raise RuntimeError("rejected ref moved")
            incoming = list((receiver / "objects").glob("tmp_objdir-incoming-*"))
            if incoming:
                raise RuntimeError(f"rejected ref unchanged, abandoned quarantine {incoming}")
        hook.unlink()
        subprocess.run(command, env=env, timeout=15, check=True)
        if (receiver / ref).read_text().strip() != tips["left"]:
            raise RuntimeError("accepted ref did not advance")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(strict=True))
