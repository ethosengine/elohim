"""Git-native adapter for the .epr-meta compose-gate — pure-function + integration tests. Run:
python3 .claude/scripts/_lib/__tests__/epr_meta_git_test.py  (exit 0 = pass)"""
import sys
from pathlib import Path

here = Path(__file__).resolve()
REPO = None
for _ in range(8):
    if (here / ".claude" / "scripts" / "_lib").is_dir():
        sys.path.insert(0, str(here / ".claude" / "scripts"))
        REPO = here
        break
    here = here.parent

from _lib import epr_meta_git as gg  # noqa: E402
from _lib.epr_meta import Verdict, is_manifest_path  # noqa: E402

_passed = 0


def check(label, cond):
    global _passed
    assert cond, f"FAIL: {label}"
    _passed += 1
    print(f"  ✅ {label}")


# ── build_write (PURE) ──
w = gg.build_write("a/b/new.md", "A", "x", head_has_parent=False)
check("new file in new subdir -> is_new + is_new_subdir",
      w == {"path": "a/b/new.md", "content": "x", "is_new": True, "is_new_subdir": True})
check("modified existing -> neither new nor new_subdir",
      gg.build_write("a/b.md", "M", "x", head_has_parent=True) == {
          "path": "a/b.md", "content": "x", "is_new": False, "is_new_subdir": False})
check("new file in EXISTING dir -> is_new but not is_new_subdir",
      gg.build_write("a/b/new.md", "A", "x", head_has_parent=True)["is_new_subdir"] is False)

# ── decide (PURE) — the ask->git mapping fork ──
check("deny blocks", gg.decide([Verdict("deny", "no", "r1")], ack=False)[0] == 1)
check("ask blocks without ack", gg.decide([Verdict("ask", "c", "r1")], ack=False)[0] == 1)
check("ask allows WITH ack", gg.decide([Verdict("ask", "c", "r1")], ack=True)[0] == 0)
check("inject advises but allows", gg.decide([Verdict("inject", "fyi", "r1")], ack=False)[0] == 0)
check("None (ungoverned) allows", gg.decide([None], ack=False)[0] == 0)
check("most-severe wins (deny over inject)",
      gg.decide([Verdict("inject", "f", "r1"), Verdict("deny", "n", "r2")], ack=False)[0] == 1)
check("empty changeset allows", gg.decide([], ack=False)[0] == 0)

# ── run() integration through the REAL cascade, via an injected fake git runner (no real repo) ──
# A frontmatter-less .md staged under genesis/docs/superpowers/plans/ must be DENIED by the real
# `doc-frontmatter-at-birth` rule — the same rule that denied this plan's own doc.
NOFM = str(REPO / "genesis/docs/superpowers/plans/__gate_probe__.md")


def fake_runner(*args):
    if args[:2] == ("diff", "--cached"):
        return f"A\t{NOFM}\n"
    if args[0] == "show":
        return "no frontmatter, just prose\n"
    if args[0] == "ls-tree":
        return "40000 tree abc\tgenesis/docs/superpowers/plans\n"  # parent dir exists
    return ""


code, msgs = gg.run("staged", None, ack=False, runner=fake_runner)
check("run() BLOCKS a frontmatter-less plan via the real .epr-meta cascade", code == 1)
check("run() surfaces the frontmatter reason",
      any("frontmatter" in m.lower() for m in msgs))

# A compliant plan (all required fields present) staged in the same tree must PASS.
def fake_runner_ok(*args):
    if args[:2] == ("diff", "--cached"):
        return f"A\t{NOFM}\n"
    if args[0] == "show":
        return "---\nid: x\nstatus: Draft\ncites: []\n---\n# ok\n"
    if args[0] == "ls-tree":
        return "40000 tree abc\tgenesis/docs/superpowers/plans\n"
    return ""


code_ok, _ = gg.run("staged", None, ack=False, runner=fake_runner_ok)
check("run() ALLOWS a plan carrying id+status+cites", code_ok == 0)

# ── is_manifest_path (PURE, lexical) — the manifest-edit exemption classifier ──
check("is_manifest_path: legacy flat .epr-meta", is_manifest_path(Path("a/b/.epr-meta")))
check("is_manifest_path: directory-form .epr-meta/manifest.md",
      is_manifest_path(Path("a/.epr-meta/manifest.md")))
check("is_manifest_path: manifest.md NOT under .epr-meta is not a manifest",
      not is_manifest_path(Path("docs/manifest.md")))
check("is_manifest_path: ordinary file is not a manifest",
      not is_manifest_path(Path("a/b/readme.md")))

# ── manifest-edit exemption for DIRECTORY-FORM manifests (verdict_for over a real temp repo) ──
# Invariant: "editing an .epr-meta is never blocked so the fix is never bricked" — must hold for the
# directory form (.epr-meta/manifest.md), not only the legacy flat file. Build a repo whose ONLY
# governance manifest is a malformed directory-form root manifest, then:
#   (a) editing that manifest itself must be EXEMPT (never ask-blocked) — so a repair can land;
#   (b) a NON-manifest file in the same tree must STILL be ask-blocked (deny->ask downgrade) — proving
#       the exemption is meaningful, not a blanket pass.
import tempfile  # noqa: E402

with tempfile.TemporaryDirectory() as _td:
    _root = Path(_td)
    (_root / ".git").mkdir()
    _metadir = _root / ".epr-meta"
    _metadir.mkdir()
    # unclosed flow mapping -> unparseable YAML -> check_meta flags it malformed
    (_metadir / "manifest.md").write_text(
        "---\nepr-meta-version: 1\nroot: true\nrules:\n  - {bad\n---\n")

    _mpath = str(_metadir / "manifest.md")
    _v_manifest = gg.verdict_for(_mpath, gg.build_write(_mpath, "M", "...", head_has_parent=True))
    check("directory-form manifest edit is EXEMPT from the malformed ask-block",
          _v_manifest is None or _v_manifest.rule_id != "epr-meta:malformed")

    (_root / "somefile.md").write_text("just prose\n")
    _other = str(_root / "somefile.md")
    _v_other = gg.verdict_for(_other, gg.build_write(_other, "M", "just prose\n", head_has_parent=True))
    check("a non-manifest file under the SAME malformed dir-form manifest IS ask-blocked",
          _v_other is not None and _v_other.cls == "ask"
          and _v_other.rule_id == "epr-meta:malformed")

# ── frame_line_is_advisory_exit_zero (plan task C7) ──
# A native verdict carrying `evidence.classificationCid` prints its `[frame]` line to stderr as an
# advisory; the exit code is the decision's (dispatch → permit → 0), never the frame's.
import contextlib  # noqa: E402
import importlib.util  # noqa: E402
import io  # noqa: E402
import os  # noqa: E402
import tempfile  # noqa: E402

from _lib import epr_client, epr_meta  # noqa: E402

_spec = importlib.util.spec_from_file_location("epr_meta_git_gate", REPO / ".claude/scripts/epr-meta-git-gate.py")
_gate = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_gate)
_CID = "bafyreifhbla6a66gg7u34dbpodxcp4h6pcuqxtxv2jkvsynwfjgnicbpxi"
_REASON = ("net-new apex-sovereignty framing needs an explicit bounded frame · frame "
           "bafyreif…zo4e · classification bafyreif…bpxi · abstain")


def _native(evidence):
    verdict = {"class": "dispatch", "ruleId": "sovereignty-ontology-guard", "reason": _REASON}
    if evidence is not None:
        verdict["evidence"] = evidence
    return {"decision": "permit", "winningClass": "dispatch", "ruleId": "sovereignty-ontology-guard",
            "reason": _REASON, "referReason": None, "verdicts": [verdict],
            "evaluator": {"id": "stub", "version": "0", "cid": "bafkreifzjut3te2nhyekklss27nh3k72ysco7y32koao5eei66wof36n5e"}}


def _run_gate(native, fmt=None, argv=("--staged",), files=("docs/w.md",), unread=()):
    """`native` is every file's native payload, or a function of the path. `unread` cannot be read."""
    saved = (gg.changed_files, gg.content_of, gg.head_has_parent, gg.verdict_for,
             epr_client.govern, epr_meta.witness, gg.format_phase)
    # The formatting phase has its own fixtures (epr_format_test.py, real repos and hooks); here
    # it is stubbed so these cases isolate the governance fold.
    gg.format_phase = lambda root, **k: (fmt or [], [], {})
    gg.changed_files = lambda mode, rng: [(path, "A") for path in files]
    gg.content_of = lambda mode, rng, path: None if path in unread else "Members hold a self-sovereign identity.\n"
    gg.head_has_parent = lambda mode, rng, path: True
    gg.verdict_for = lambda path, write: Verdict("dispatch", _REASON, "sovereignty-ontology-guard")
    epr_client.govern = lambda root, path, *a, **k: native(path) if callable(native) else native
    epr_meta.witness = lambda *a, **k: None
    cwd = os.getcwd()
    err, out = io.StringIO(), io.StringIO()
    try:
        with tempfile.TemporaryDirectory() as td:
            (Path(td) / ".git").mkdir()
            os.chdir(td)
            with contextlib.redirect_stderr(err), contextlib.redirect_stdout(out):
                code = _gate.main(list(argv))
    finally:
        os.chdir(cwd)
        (gg.changed_files, gg.content_of, gg.head_has_parent, gg.verdict_for,
         epr_client.govern, epr_meta.witness, gg.format_phase) = saved
    _run_gate.stdout = out.getvalue()
    return code, err.getvalue()


_code, _err = _run_gate(_native({"classificationCid": _CID, "reason": _REASON}))
check("frame line: the git gate exits 0 on a frame-judged dispatch permit", _code == 0)
check("frame line: stderr carries the advisory `[frame]` line naming `frame bafy`",
      "[frame] " in _err and "frame bafy" in _err)
check("frame line: stderr names the full classification CID", f"classification {_CID}" in _err)
_code, _err = _run_gate(_native(None))
check("no evidence: exit 0 and no `[frame]` line", _code == 0 and "[frame]" not in _err)

# ── --count-native: a file the native evaluator did not answer for is counted, never a decision ──
_two = {"files": ("docs/w.md", "docs/x.md")}
_lost = lambda path: None if path == "docs/x.md" else _native(None)  # noqa: E731
_plain = _run_gate(_lost, argv=("--range", "A..B"), **_two)
check("without the flag the gate prints nothing on stdout", _run_gate.stdout == "")
_counted = _run_gate(_lost, argv=("--count-native", "--range", "A..B"), **_two)
check("--count-native says one of two files got no native answer",
      _run_gate.stdout == "native evaluator answered for 1 of 2 changed files\n")
check("…and changes neither the exit code nor stderr", _counted == _plain and _plain[0] == 0)
_run_gate(_native(None), argv=("--count-native", "--range", "A..B"), **_two)
check("--count-native: every file answered for", "answered for 2 of 2 " in _run_gate.stdout)
_run_gate(_native(None), argv=("--count-native", "--range", "A..B"), unread=("docs/x.md",), **_two)
check("--count-native: an answer about a file that could not be read is no answer",
      "answered for 1 of 2 " in _run_gate.stdout)
_run_gate({"error": "no decision"}, argv=("--count-native", "--range", "A..B"), **_two)
check("--count-native: a payload that holds no decision is no answer", "answered for 0 of 2 " in _run_gate.stdout)

# ── the formatting phase folds into the exit OUTSIDE the two-host comparison ──
_DRIFT = Verdict("deny", "x.rs was rustfmt-formatted at HEAD and this commit leaves it unformatted",
                 "commit-format-ratchet", "formatting-drift")
_MISSING = Verdict("ask", "rustfmt is not installed. Cure: rustup component add rustfmt --toolchain 1.96.1",
                   "commit-format-ratchet:missing-tool", "missing-tool")
_code, _err = _run_gate(_native(None), fmt=[("x.rs", _DRIFT)])
check("format drift refuses even when the native evaluator PERMITS", _code == 1)
check("…without an EVALUATOR DISAGREEMENT (formatting is not a compared decision)",
      "DISAGREEMENT" not in _err and "commit refused by the formatting ratchet" in _err)
os.environ["EPR_META_ACK"] = "1"
try:
    _code_ack, _ = _run_gate(_native(None), fmt=[("x.rs", _DRIFT)])
    _code_missing_ack, _err_m = _run_gate(_native(None), fmt=[("(staged index)", _MISSING)])
finally:
    del os.environ["EPR_META_ACK"]
check("EPR_META_ACK=1 does not waive formatting drift (deny)", _code_ack == 1)
check("EPR_META_ACK=1 acknowledges a missing formatter (ask)", _code_missing_ack == 0
      and "acknowledged" in _err_m)
_code_m, _err_m = _run_gate(_native(None), fmt=[("(staged index)", _MISSING)])
check("a missing formatter refuses with its cure without acknowledgement",
      _code_m == 1 and "rustup component add rustfmt" in _err_m)

# ── a staged-mode internal error refuses (named cure); --range keeps fail-open ──
import subprocess  # noqa: E402

_env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
with tempfile.TemporaryDirectory() as _td:
    _boom = Path(_td) / "boom.py"
    _boom.write_text(
        "import runpy, sys\n"
        f"sys.path.insert(0, {str(REPO / '.claude/scripts')!r})\n"
        "from _lib import epr_meta_git\n"
        "def _raise(*a, **k): raise RuntimeError('engine exploded')\n"
        "epr_meta_git.format_phase = _raise\n"
        "epr_meta_git.changed_files = _raise\n"
        f"sys.argv = [{str(REPO / '.claude/scripts/epr-meta-git-gate.py')!r}] + sys.argv[1:]\n"
        "runpy.run_path(sys.argv[0], run_name='__main__')\n")
    _staged = subprocess.run([sys.executable, str(_boom), "--staged"], cwd=_td, env=_env,
                             capture_output=True, text=True)
    _ranged = subprocess.run([sys.executable, str(_boom), "--range", "A..B"], cwd=_td, env=_env,
                             capture_output=True, text=True)
check("--staged: an internal error REFUSES with a named cure",
      _staged.returncode == 1 and "--no-verify" in _staged.stderr)
check("--range: an internal error keeps the fail-open posture", _ranged.returncode == 0)

print(f"\n{_passed} checks passed")
