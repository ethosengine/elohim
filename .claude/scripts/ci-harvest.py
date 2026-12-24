#!/usr/bin/env python3
"""ci-harvest — deterministic Jenkins findings harvester (findings-sentinel
pattern, instantiation B — spec: findings-sentinel-pattern-design §3.1).

Pulls completed builds since a per-job cursor from the anonymous Jenkins
JSON API, fingerprints failures into the CI findings ledger, tracks
occurrence counts (flake evidence) and green watermarks (closure-by-
disappearance evidence), and splits FRESH regressions (urgent, now-work)
from recurring signatures (backlog-work → triage dispatch directive).

Stores:
  .claude/data/ci-cursor.json    {jobs:{job:last_build}, green:{job:last_green}}
  .claude/data/ci-findings.jsonl one line per LIVE finding:
      {ts, fp, class:"ci-failure", category, job, line, status, seen,
       first_build, last_build, backlog?}
      status: open → triaged → blocked (triage owns transitions; closure =
      DELETION when the fingerprint stays gone — sweep-confirmed).

Modes:
  (default)      harvest all jobs since cursor; human-readable summary
  --hook         harvest; emit SessionStart-hook JSON (silent when nothing)
  --dispatch     also emit the agent-dispatch imperative for new/reopened
                 findings. OFF by default: an ordinary session gets a passive
                 one-line notice and decides for itself. Pass this only from a
                 topical surface — pipeline/CI work, a /shift kickoff, or a
                 stasis sweep — where draining the ledger IS the session's job.
  --attest N     attest and observe one orchestrator wave, including outside the listing window
  --branch NAME  with --attest: that run of orchestrator job NAME (PR-219) instead of dev's. Writes
                 the Edge note that carries its gate observation; no cursor, no ledger, no observation
  --jobs a,b     restrict harvest to listed jobs

Fail-safe: in --hook mode every error exits 0 silently — a Jenkins outage
must never break session start.
"""

import argparse
import contextlib
import signal
import fcntl
import hashlib
import json
import os
import re
import sys
import shutil
import subprocess
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # .claude/scripts
from _lib import concern_routes  # noqa: E402

JENKINS = "https://jenkins.ethosengine.com"
BRANCH = "dev"
JOBS = [
    "elohim",
    "elohim-edge",
    "elohim-genesis",
    "elohim-holochain",
    "elohim-orchestrator",
    "elohim-sophia",
    "elohim-steward",
    "elohim-storybook",
]
RED = {"FAILURE", "UNSTABLE"}
CONFIRM_STREAK = 3  # consecutive greens that confirm a triaged fix (disappearance)
RECENT_WINDOW = 15  # rolling per-job result window (pass/unstable/fail ratio rails)
SHALLOW_INIT = 5  # first run: look back this many builds, never full history
MAX_BUILDS_PER_JOB = 10  # per harvest run
MAX_NEW_FINDINGS = 12  # ledger appends per run (per-build console findings also capped)
# Generic failure banners duplicate sibling findings but remain useful as the only signal.
GENERIC_FAILURE_BANNERS = frozenset({"DNA BUILD FAILED"})
MAX_CONSOLE_FINDINGS_PER_BUILD = 4

# bash `set -x` trace lines are COMMAND ECHOES, not output — a tool-name token
# in the taxonomy must never match them (edge #1137: four `+ nerdctl … rmi`
# echoes of a SUCCEEDING cleanup step burned the whole console-findings budget
# while the one real rmi failure in the same tail went uncaptured; backlog
# ci-harvest-nerdctl-cleanup-echo-overcapture).
_CMD_ECHO = re.compile(r"^\s*\+ ")

# `kubectl rollout status` NARRATES ITS WAY TO SUCCESS: "Waiting for deployment
# … rollout to finish: 0 out of 1 new replicas have been updated…" is what a
# HEALTHY rollout prints, and two lines later comes "deployment … successfully
# rolled out". These are step OUTPUT (not `set -x` echoes), so _CMD_ECHO cannot
# catch them — edge #1195–#1293 filed four DEPLOYMENT fingerprints
# (3efa4f507399/2e71d043c742/ca397410678e/ffb17d09045a) off rollouts that all
# SUCCEEDED, while the real stage-level unstable() cause (RBAC drift) went
# uncaptured; backlog ci-harvest-rollout-progress-overcapture.
#
# Soundness: skipping progress chatter never hides a real rollout failure —
# when a rollout genuinely stalls, kubectl emits a SEPARATE error line
# ("error: timed out waiting for the condition" / "exceeded its progress
# deadline") that is not progress-shaped and still classifies.
_BENIGN_PROGRESS = re.compile(
    r"^\s*(?:"
    r"Waiting for (?:deployment|rollout|statefulset|partitioned)\b"
    r"|(?:deployment|statefulset|daemon set|daemonset)\b.*\bsuccessfully rolled out\b"
    r"|statefulset rolling update complete\b"
    r")",
    re.IGNORECASE,
)
MAX_FAILED_TESTS_PER_BUILD = 8
CONSOLE_TAIL = 60_000  # bytes of console tail to classify
HTTP_TIMEOUT = 8

PROJECT = os.environ.get("CLAUDE_PROJECT_DIR") or os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
)
CURSOR_PATH = os.path.join(PROJECT, ".claude", "data", "ci-cursor.json")
LEDGER_PATH = os.path.join(PROJECT, ".claude", "data", "ci-findings.jsonl")
TAXONOMY_PATH = os.path.join(PROJECT, ".claude", "data", "failure-taxonomy.json")
HABITS_PATH = os.path.join(PROJECT, "genesis", "manifests", "habits.yaml")


def device_store_root(root):
    """The checkout whose `.eprfs/status/` holds the device's one flow store for `root`: `root`
    itself, or for a linked worktree its main checkout (placement design 2026-11-23 §2.3).

    The same reading as `_lib.epr_meta.findings_root`, kept here because the orchestrator-tree
    harvest suite runs this script in a copied view that holds only the files
    `genesis/orchestrator/gate-python.mjs` lists, and epr_meta is not one of them. Read from
    files alone: a linked worktree's `.git` file names a gitdir holding a `commondir` file; a
    submodule's gitdir has none. Anything unreadable keeps `root`."""
    root = os.path.realpath(root)
    try:
        with open(os.path.join(root, ".git"), encoding="utf-8") as handle:
            text = handle.read()
    except (OSError, UnicodeDecodeError):
        return root  # an ordinary checkout (.git is a directory) or a non-git fixture
    line = next((l for l in text.splitlines() if l.startswith("gitdir:")), None)
    if line is None:
        return root
    gitdir = os.path.join(root, line[len("gitdir:"):].strip())
    try:
        with open(os.path.join(gitdir, "commondir"), encoding="utf-8") as handle:
            common = handle.read().strip()
    except (OSError, UnicodeDecodeError):
        return root  # a submodule, or a gitdir that is not a linked worktree's
    main = os.path.dirname(os.path.realpath(os.path.join(gitdir, common)))
    return main if os.path.isdir(os.path.join(main, ".git")) else root

# The exact banner run-dataplane-validation.sh prints on a gate-skip (no
# quiesce predicate satisfied — the measure never ran). This is an algedonic
# signal (pain = a held state), so it gets a FIXED identifier — repeat
# no-measures dedupe to ONE open finding rather than piling up per-build.
_NO_MEASURE_BANNER = "=== Dataplane Validation: DID NOT MEASURE ==="
_NO_MEASURE_IDENT = "dataplane-validation-did-not-measure"

# A build its OWN clock killed. Of the three ABORTED shapes the museum names
# (superseded, restart-orphaned, manual stop) none is a verdict — but a
# pipeline that outgrows its budget IS a signal, and RED alone never sees it:
# from 09-19 to 09-22 the orchestrator hit its 240-minute limit on seven of
# eleven runs and app delivered zero of eight dispatches while this ledger
# stayed quiet. Jenkins prints this line when a timeout() step fires.
_BUDGET_TIMEOUT_LINE = "Timeout has been exceeded"
_BUDGET_EXHAUSTED_IDENT = "pipeline-budget-exhausted"
_RESTART_SIGNATURE = re.compile(r"Waiting for reconnection of .+ before proceeding with build|Failed to load program")

# ── Stage clock (native-delivery sprint Lane D2; evidence-ladder spec §8) ────────────────────
# app #1718–#1726 each spent 122–132 min inside ONE stage waiting out the fleet's post-roll
# window, and this ledger kept one fingerprint for all of it with no duration anywhere.
# Durations stay OUT of fingerprint() (a duration there mints a finding per build); they ride as
# the `durationMillis` FIELD instead. The budget is DECLARED, not a constant: the
# stage-wallclock-ceiling@1 lens in measures.yaml (hard, in minutes, and the concern it prices).
# Only jobs listed here are scanned; the stage pattern mirrors delivery-series.mjs.
MEASURES_PATH = os.path.join(PROJECT, ".claude", "epr-meta", "measures.yaml")
_STAGE_BUDGET_LENS = "stage-wallclock-ceiling"
_STAGE_BUDGET_JOBS = {"elohim": re.compile(r"\bpublish\b.*\bverify\b", re.IGNORECASE)}
# A stage Jenkins marks FAILED/ABORTED only because an earlier stage failed still reports a
# sub-second duration; it never ran, so it has no clock.
_SKIPPED_AFTER_FAILURE_MS = 1000
# The habit a budget class threatens when the registry cannot be read — the same address the
# lens declares; used only so an unreadable registry does not strip a timeout's address.
_BUDGET_CONCERN_FALLBACK = "push-delivers-within-budget"
DELIVERY_SERIES = os.path.join(PROJECT, "genesis", "orchestrator", "delivery-series.mjs")
DELIVERY_JOB = "elohim"
ATTEST_JOB = "elohim-orchestrator"
OBSERVE_PIPELINE = "elohim-edge"
BRIT_ATTEST = os.path.join(PROJECT, "genesis", "orchestrator", "scripts", "brit-attest.mjs")
OFFER_PATH = "bridges/.epr-meta/offers/jenkins-edge-pipeline.offer.md"
ATTESTED = {"SUCCESS", "UNSTABLE", "FAILURE", "ABORTED"}

# ── Quiesce leg ──────────────────────────────────────────────────────────────
# The fleet-quiesce gate prints, once per poll, everything needed to understand
# why the fleet did or did not settle — then discards it into a console log that
# ages out. It gates ALL saga evidence and passed 2 of the last 8 builds, yet its
# time-to-pass, blocking leg and reset causes were recorded nowhere.
#
# The PARSER lives in genesis/scripts/quiesce-timeline.py, deliberately NOT under
# .claude/: it is tooling for reading our own simulacra, so any agent (Codex,
# Gemini, a human at a terminal) can reach for it, and the gate's log format has
# exactly ONE reader to update. This module only supplies the fetch, the
# idempotence and the append.
QUIESCE_JOB = "elohim-edge"
QUIESCE_TAIL = 420_000  # must clear the ~230KB of validation log that follows the gate
QUIESCE_PATH = os.path.join(PROJECT, ".claude", "data", "quiesce-timeline.jsonl")

_quiesce_parse = None  # resolved lazily; a missing shared tool must not break harvest


def _load_quiesce_parser():
    """Import parse_quiesce from the shared genesis tool (hyphenated filename)."""
    global _quiesce_parse
    if _quiesce_parse is not None:
        return _quiesce_parse
    try:
        import importlib.util

        path = os.path.join(PROJECT, "genesis", "scripts", "quiesce-timeline.py")
        spec = importlib.util.spec_from_file_location("quiesce_timeline", path)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        _quiesce_parse = mod.parse_quiesce
    except Exception:
        _quiesce_parse = False  # sentinel: tried and unavailable
    return _quiesce_parse

ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")


# One hook deadline, including initial reads. The last ten seconds belong to
# persistence/render. SIGALRM bounds total response time (socket timeouts alone do not).
HOOK_DEADLINE = None
PERSIST_RESERVE_S = 10


def remaining(limit, persistence=False):
    if HOOK_DEADLINE is None:
        return limit
    left = HOOK_DEADLINE - time.monotonic() - (0 if persistence else PERSIST_RESERVE_S)
    if left <= 0:
        raise TimeoutError("hook budget exhausted; retry next harvest")
    return min(limit, left)


def budget_available():
    try:
        remaining(1)
        return True
    except TimeoutError:
        return False


def reserve_persistence():
    if HOOK_DEADLINE is not None:
        signal.signal(signal.SIGALRM, lambda _signum, _frame: sys.exit(0))
        signal.setitimer(signal.ITIMER_REAL, max(0.001, HOOK_DEADLINE - time.monotonic()))


def budget_alarm(_signum, _frame):
    raise TimeoutError("hook budget exhausted; retry next harvest")


def read_many(fn, values):
    # No worker may outlive a hook's deadline or delay interpreter shutdown.
    if HOOK_DEADLINE is not None:
        out = []
        for value in values:
            remaining(1)
            out.append(fn(value))
        return out
    with ThreadPoolExecutor(max_workers=6) as ex:
        return list(ex.map(fn, values))


@contextlib.contextmanager
def cursor_lock():
    os.makedirs(os.path.dirname(CURSOR_PATH), exist_ok=True)
    with open(CURSOR_PATH + ".lock", "a") as lock:
        if HOOK_DEADLINE is not None:
            remaining(1, persistence=True)
        fcntl.flock(lock, fcntl.LOCK_EX | (fcntl.LOCK_NB if HOOK_DEADLINE is not None else 0))
        try:
            yield
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)


@contextlib.contextmanager
def ledger_lock():
    os.makedirs(os.path.dirname(LEDGER_PATH), exist_ok=True)
    with open(LEDGER_PATH + ".lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | (fcntl.LOCK_NB if HOOK_DEADLINE is not None else 0))
        try:
            yield
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)


def merge_cursor(cursor):
    """Merge under the cursor lock; stale harvests cannot erase a newer memo or watermark."""
    current = load_cursor()
    disk_jobs = dict(current.get("jobs", {}))
    for section, incoming in cursor.items():
        if not isinstance(incoming, dict):
            current[section] = incoming
            continue
        dest = current.setdefault(section, {})
        for key, value in incoming.items():
            if section in ("jobs", "green"):
                dest[key] = max(dest.get(key, 0), value)
            elif section in ("recent", "green_streak"):
                if cursor.get("jobs", {}).get(key, 0) >= disk_jobs.get(key, 0):
                    dest[key] = value
            else:
                dest.setdefault(key, value)
    cursor.clear()
    cursor.update(current)


def get_json(path):
    req = urllib.request.Request(JENKINS + path, headers={"Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=remaining(HTTP_TIMEOUT)) as resp:
        return json.loads(resp.read().decode("utf-8", "replace"))


def get_console_tail(job, build, nbytes=None):
    """Tail of the console via progressiveText (X-Text-Size two-step).

    `nbytes` overrides CONSOLE_TAIL. The quiesce leg needs a much larger window:
    the fleet-quiesce block sits ~230KB before the end of an edge log (the whole
    Dataplane Validation suite runs after it), so the default 60KB tail cannot
    see it at all.
    """
    n = nbytes or CONSOLE_TAIL
    base = f"/job/{job}/job/{BRANCH}/{build}/logText/progressiveText"
    probe = urllib.request.Request(JENKINS + base + "?start=2000000000")
    with urllib.request.urlopen(probe, timeout=remaining(HTTP_TIMEOUT)) as resp:
        size = int(resp.headers.get("X-Text-Size", "0"))
    if size <= 0:
        return ""
    start = max(0, size - n)
    req = urllib.request.Request(JENKINS + base + f"?start={start}")
    with urllib.request.urlopen(req, timeout=remaining(HTTP_TIMEOUT * 4)) as resp:
        return resp.read(n + 4096).decode("utf-8", "replace")


def load_quiesce_seen():
    """Build numbers already recorded — the leg is idempotent across harvests."""
    seen = set()
    try:
        with open(QUIESCE_PATH, "r", encoding="utf-8") as fh:
            for line in fh:
                line = line.strip()
                if not line:
                    continue
                try:
                    seen.add(json.loads(line)["build"])
                except (json.JSONDecodeError, KeyError):
                    continue
    except OSError:
        pass
    return seen


def append_quiesce(rec):
    try:
        os.makedirs(os.path.dirname(QUIESCE_PATH), exist_ok=True)
        with open(QUIESCE_PATH, "a", encoding="utf-8") as fh:
            fh.write(json.dumps(rec) + "\n")
    except OSError:
        pass  # never fail a harvest over a telemetry append


def harvest_quiesce(build, result, seen_builds):
    """Fetch one edge build's console and delegate parsing to the shared tool.

    Returns None when there is nothing honest to say — instrument outage, gate
    never ran, or already recorded. Never a zero: ABSENT is not the same as
    "the fleet settled instantly".
    """
    if build in seen_builds:
        return None
    parse = _load_quiesce_parser()
    if not parse:
        return None
    try:
        text = get_console_tail(QUIESCE_JOB, build, nbytes=QUIESCE_TAIL)
    except Exception:
        return None  # instrument outage: record nothing rather than a false zero
    rec = parse(build, text, build_result=result)
    if rec is None:
        return None
    rec["job"] = QUIESCE_JOB
    rec["harvested_at"] = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    return rec


def normalize(line):
    """Build-invariant error-line normalization: same failure across builds
    must produce one fingerprint."""
    line = ANSI.sub("", line)
    line = re.sub(r"\s+", " ", line).strip()
    line = re.sub(r"\b\d{1,3}(?:\.\d{1,3}){3}\b", "#", line)  # IPv4 (worker churn)
    # Jenkins k8s agent-pod names (<job>-<build>-<5>-<5>-<5>, e.g.
    # elohim-edge-dev-1343-2xj5w-f2tpg-w93g9). The 5-char suffixes are neither
    # 7+-hex nor duration-shaped, so without this the hash scrub below misses
    # them and EVERY controller restart mints a fresh fingerprint for the same
    # concern — one background triage dispatch per pod name. Runs before the
    # hash scrub so the whole name is consumed intact.
    line = re.sub(r"\b[a-z0-9]+(?:-[a-z0-9]+)*-[a-z0-9]{5}-[a-z0-9]{5}-[a-z0-9]{5}\b", "#", line)
    line = re.sub(r":\d+(?::\d+)?", ":#", line)  # file:line(:col) refs / ports
    line = re.sub(r"\b[0-9a-f]{7,64}\b", "#", line)  # hashes / build ids
    line = re.sub(r"\b\d+(?:\.\d+)?(?:ms|s|m|h)\b", "#", line)  # durations
    line = re.sub(r"\b20\d{2}-\d{2}-\d{2}[T ][\d:.]+\S*", "#", line)  # timestamps
    return line[:300]


def fingerprint(job, category, identifier):
    # Identifier stays case-exact (test names are case-sensitive identifiers);
    # job/category are developer-controlled vocabulary, normalized lower.
    norm = f"{job.lower()}|{category.lower()}|{identifier}"
    return hashlib.sha256(norm.encode()).hexdigest()[:12]


def load_taxonomy():
    try:
        with open(TAXONOMY_PATH, encoding="utf-8") as fh:
            cats = json.load(fh).get("categories", {})
        out = []
        for name, spec in cats.items():
            try:
                out.append((name, spec.get("pipelines", []), re.compile(spec["search"]),
                            spec.get("max", 5)))
            except (KeyError, re.error):
                continue
        return out
    except (OSError, json.JSONDecodeError):
        return []


def load_jsonl(path):
    entries = []
    if os.path.exists(path):
        with open(path, encoding="utf-8", errors="replace") as fh:
            for raw in fh:
                try:
                    entries.append(json.loads(raw))
                except json.JSONDecodeError:
                    continue
    return entries


def write_jsonl(path, entries):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as fh:
        for e in entries:
            fh.write(json.dumps(e, ensure_ascii=False) + "\n")
    os.replace(tmp, path)


def load_cursor():
    try:
        with open(CURSOR_PATH, encoding="utf-8") as fh:
            c = json.load(fh)
            c.setdefault("jobs", {})
            c.setdefault("green", {})
            return c
    except (OSError, json.JSONDecodeError):
        return {"jobs": {}, "green": {}}


def _no_measure_concern():
    """Route the no-measure finding to the active habit's @concern: address.
    Guard FileNotFoundError → empty context (honest absence, never guessed)."""
    try:
        with open(HABITS_PATH, encoding="utf-8") as fh:
            context = {"active_concern": concern_routes.active_concern(fh.read())}
    except FileNotFoundError:
        context = {}
    return concern_routes.route("ci-no-measure", context)


def _scan_for_banner(tail):
    """Detect the fixed NO_MEASURE banner in a console tail. Independent of
    both the failed-test-case pass and the taxonomy scan — a red build that
    already produced other findings (failed tests, taxonomy matches) can
    STILL be a gate-skip no-measure, so this must be checked unconditionally
    rather than gated behind "any findings yet?". One banner is enough; the
    identifier is FIXED regardless of surrounding console text, so at most
    one finding is ever returned here (not subject to
    MAX_CONSOLE_FINDINGS_PER_BUILD, which bounds the taxonomy scan below).
    Returns a finding dict or None."""
    for line in tail.splitlines():
        if _NO_MEASURE_BANNER in line:
            return {
                "category": "NO_MEASURE",
                "ident": _NO_MEASURE_IDENT,
                "display": _NO_MEASURE_BANNER,
                "class": "ci-no-measure",
                "concern": _no_measure_concern(),
            }
    return None


def declared_stage_budget(path=None):
    """(minutes, concern) from the stage-wallclock-ceiling lens, or (None, None).

    Stdlib only (harvest must not import yaml): the lens is one flat `  - id:` block, so its
    `hard:` and `concern:` keys are read by regex. An unreadable registry is honest absence —
    no budget means no STAGE_OVER_BUDGET finding, never a guessed number."""
    try:
        with open(path or MEASURES_PATH, encoding="utf-8") as fh:
            text = fh.read()
    except OSError:
        return (None, None)
    for block in re.split(r"\n(?=  - id: )", text):
        if not block.startswith(f"  - id: {_STAGE_BUDGET_LENS}\n"):
            continue
        hard = re.search(r"^    hard: ([0-9.]+)\s*$", block, re.M)
        concern = re.search(r"^    concern: ([a-z0-9][a-z0-9-]*)\s*$", block, re.M)
        return (float(hard.group(1)) if hard else None,
                concern.group(1) if concern else None)
    return (None, None)


def _budget_concern():
    return declared_stage_budget()[1] or _BUDGET_CONCERN_FALLBACK


def _stage_ran(stage):
    status = stage.get("status")
    if status in (None, "NOT_EXECUTED", "IN_PROGRESS"):
        return False
    return not (status in ("FAILED", "ABORTED")
                and (stage.get("durationMillis") or 0) < _SKIPPED_AFTER_FAILURE_MS)


def _scan_stages_over_budget(job, describe, budget_minutes, concern):
    """Stages of one build (wfapi/describe body) that ran longer than the declared budget.

    Pure. The fingerprint input is `stage:<name>` only; the duration is the `durationMillis`
    field, so a recurring slow stage bumps one finding instead of minting one per build."""
    pattern = _STAGE_BUDGET_JOBS.get(job)
    if pattern is None or not budget_minutes or not isinstance(describe, dict):
        return []
    out = []
    for st in describe.get("stages") or []:
        name = st.get("name") or ""
        ms = st.get("durationMillis") or 0
        if not pattern.search(name) or not _stage_ran(st) or ms <= budget_minutes * 60_000:
            continue
        finding = {
            "category": "STAGE_OVER_BUDGET",
            "ident": f"stage:{name}",
            "display": f"stage {name} ran {round(ms / 60_000, 1)} min > declared budget "
                       f"{budget_minutes:g} min ({_STAGE_BUDGET_LENS}@1)",
            "class": "ci-failure",
            "durationMillis": ms,
        }
        routed = concern_routes.route("ci-stage-over-budget", {"concern": concern})
        if routed:
            finding["concern"] = routed
        out.append(finding)
    return out


def _unclassified_from_describe(describe):
    """The stage-granularity fallback for a red build nothing classified, with its clock."""
    stage = None
    for st in (describe or {}).get("stages", []) if isinstance(describe, dict) else []:
        if st.get("status") in ("FAILED", "UNSTABLE"):
            stage = st
            break
    if stage is None:
        return {"category": "UNCLASSIFIED", "ident": "unclassified",
                "display": "red build, unclassified", "class": "ci-failure"}
    ident = f"stage:{stage.get('name')}"
    return {"category": "UNCLASSIFIED", "ident": ident, "display": f"red build, {ident}",
            "class": "ci-failure", "durationMillis": stage.get("durationMillis") or 0}


def _get_describe(job, build):
    try:
        return get_json(f"/job/{job}/job/{BRANCH}/{build}/wfapi/describe")
    except (urllib.error.URLError, urllib.error.HTTPError, json.JSONDecodeError, OSError):
        return None


def delivery_folds(series):
    """[(measure, value, reason)] to fold from `delivery-series.mjs --stages --json`.

    Pure. No publish+verify reading → no stage-wallclock fold (skipped, never 0). Nothing
    delivered → the hours spent are folded as a LOWER BOUND on cost, and the reason says so."""
    s = ((series or {}).get("pipelines") or {}).get(DELIVERY_JOB)
    if not isinstance(s, dict) or not s.get("considered"):
        return []
    out = []
    n = s.get("considered")
    phase = s.get("publishVerify") or {}
    p90 = phase.get("p90Min") if phase.get("n") != 0 else None
    source = "publish+verify phases"
    if not isinstance(p90, (int, float)):
        stage = (s.get("stages") or {}).get("Publish and Verify App Delivery") or {}
        p90 = stage.get("p90Min") if stage.get("n", 0) > 0 else None
        source = "whole Publish and Verify App Delivery stage (phase cases absent)"
    if isinstance(p90, (int, float)):
        out.append(("stage-wallclock@1", p90,
                    f"ci-harvest: {DELIVERY_JOB}/dev {source} p90 over the last {n} builds"))
    cost = s.get("costPerDeliveredHours")
    hours = s.get("pipelineHours")
    if isinstance(cost, (int, float)):
        out.append(("delivery-cost@1", cost,
                    f"ci-harvest: {hours} pipeline-h / {s.get('delivered')} delivered over {n} builds"))
    elif isinstance(hours, (int, float)):
        out.append(("delivery-cost@1", hours,
                    f"ci-harvest: 0 delivered over {n} builds — {hours} pipeline-h spent is a "
                    f"lower bound; the cost per bundle is unbounded"))
    return out


def record_delivery_measures():
    """Fold stage-wallclock@1 / delivery-cost@1 through the native observation verb.

    Fail-open end to end (no node, Jenkins unreadable, no epr binary): a harvest never fails
    over a telemetry fold. Returns the folds that landed."""
    import subprocess

    try:
        r = subprocess.run(["node", DELIVERY_SERIES, "--stages", "--json", "--window", "10",
                            "--pipelines", DELIVERY_JOB],
                           capture_output=True, text=True, timeout=remaining(45), cwd=PROJECT)
        series = json.loads(r.stdout) if r.stdout.strip() else None
    except (OSError, subprocess.SubprocessError, ValueError):
        return []
    landed = []
    # The emitter may probe and invoke multiple native commands. Bound the entire
    # emitter process by the same remaining budget, including all of its children.
    emit_code = (
        "import json,sys; sys.path.insert(0, sys.argv[1]); import _observation; "
        "v=json.load(sys.stdin); "
        "sys.exit(0 if _observation.emit(v['measure'], '.', v['value'], "
        "reason=v['reason'], root=v['root']) else 1)"
    )
    for measure, value, reason in delivery_folds(series):
        try:
            result = subprocess.run(
                [sys.executable, "-c", emit_code, os.path.join(PROJECT, ".claude", "hooks")],
                input=json.dumps({"measure": measure, "value": value, "reason": reason, "root": PROJECT}),
                capture_output=True, text=True, timeout=remaining(15), cwd=PROJECT)
            if result.returncode == 0:
                landed.append((measure, value))
        except (OSError, subprocess.SubprocessError):
            break
    return landed


def _scan_for_budget_timeout(tail):
    """An ABORTED build whose own timeout fired, as a finding; None otherwise.

    Superseded runs and manual stops carry no timeout line and stay ignored.
    A controller restart can also expire a stage timeout during the outage;
    that shape belongs to CONTROLLER_RESTART (not a budget signal), so its
    signature suppresses this finding."""
    if not tail or _BUDGET_TIMEOUT_LINE not in tail:
        return None
    if _RESTART_SIGNATURE.search(tail):
        return None
    finding = {
        "category": "BUDGET_EXHAUSTED",
        "ident": _BUDGET_EXHAUSTED_IDENT,
        "display": "ABORTED by its own timeout — the pipeline outgrew its wall-clock budget",
        "class": "ci-failure",
    }
    routed = concern_routes.route("ci-budget-exhausted", {"concern": _budget_concern()})
    if routed:
        finding["concern"] = routed
    return finding


def _scan_console(tail, taxonomy, job):
    """Pure console-tail taxonomy classification (NO_MEASURE banner
    detection is a separate, unconditional pass — see _scan_for_banner).
    Takes the tail TEXT directly (the network fetch is the caller's job) so
    it's unit-testable without hitting Jenkins.
    Returns a list of finding dicts: {category, ident, display, class,
    concern?}. The `concern` key itself is present only when
    concern_routes resolves one for a taxonomy match; the caller (reconcile)
    additionally drops a falsy/None concern from the persisted ledger entry
    — omission-unless-resolved is a property of the PERSISTED entry, not of
    every dict this function (or _scan_for_banner) returns."""
    findings = []

    cats = [t for t in taxonomy if any(p in job for p in t[1])] or taxonomy
    seen_lines = set()
    for name, _pipes, rx, _mx in cats:
        for line in tail.splitlines():
            if _CMD_ECHO.match(line):
                continue  # set -x echo — a command, not a failure
            if _BENIGN_PROGRESS.match(line):
                continue  # progress chatter of a SUCCEEDING step
            if rx.search(line):
                norm = normalize(line)
                if norm and norm not in seen_lines:
                    seen_lines.add(norm)
                    finding = {"category": name, "ident": norm, "display": norm, "class": "ci-failure"}
                    m = concern_routes._CONCERN_TAG.search(line)
                    if m:
                        concern = concern_routes.route("ci-failure", {"concern": m.group(1)})
                        if concern:
                            finding["concern"] = concern
                    findings.append(finding)
                    if len(findings) >= MAX_CONSOLE_FINDINGS_PER_BUILD:
                        return findings
    return findings


def collect_build_findings(job, build, taxonomy, describe=None):
    """Findings for one red build: failed tests first, console classification
    as the fallback/supplement. Returns [{category, ident, display, class,
    concern?}].

    The NO_MEASURE banner check (step 2) runs UNCONDITIONALLY on every red
    build — a build that already has failed-test findings (step 1) can
    still be a gate-skip no-measure, and a build already at the failed-test
    cap must not lose the banner by returning early. The taxonomy scan
    (step 3) stays a fallback/supplement: it only runs when steps 1+2
    together produced nothing, same as before this fix (the guard's
    left-hand side just grew to include the banner check's result)."""
    findings = []
    # 1. Failed test cases (UNSTABLE builds usually have a testReport).
    # Caps at MAX_FAILED_TESTS_PER_BUILD but does NOT return early — step 2
    # (banner) must still run even when this cap is hit.
    try:
        tr = get_json(
            f"/job/{job}/job/{BRANCH}/{build}/testReport/api/json"
            "?tree=suites[cases[className,name,status]]"
        )
        for suite in tr.get("suites", []):
            for case in suite.get("cases", []):
                if case.get("status") in ("FAILED", "REGRESSION"):
                    if len(findings) >= MAX_FAILED_TESTS_PER_BUILD:
                        break
                    ident = f'{case.get("className", "?")}.{case.get("name", "?")}'
                    findings.append(
                        {"category": "TEST_FAILURE", "ident": ident, "display": ident, "class": "ci-failure"}
                    )
    except (urllib.error.URLError, urllib.error.HTTPError, json.JSONDecodeError, OSError):
        pass  # no test report — fall through to console classification

    # 2. NO_MEASURE banner — always checked, independent of step 1's result.
    # Fetches the tail once and reuses it for step 3 below.
    tail = None
    try:
        tail = get_console_tail(job, build)
    except (urllib.error.URLError, urllib.error.HTTPError, OSError):
        tail = None
    if tail is not None:
        banner_finding = _scan_for_banner(tail)
        if banner_finding is not None:
            findings.append(banner_finding)

    # 3. Console-tail taxonomy classification — fallback/supplement only
    # when nothing has been classified yet (failed tests nor the banner).
    if not findings and tail is not None:
        findings.extend(_scan_console(tail, taxonomy, job))

    # 4. Nothing classified: record the red at stage granularity if possible, with that
    # stage's clock as a field (never a fingerprint input).
    if not findings:
        findings.append(_unclassified_from_describe(describe or _get_describe(job, build)))
    if len(findings) > 1:
        findings = [f for f in findings if f["display"] not in GENERIC_FAILURE_BANNERS]
    return findings


def harvest_job(job, cursor, taxonomy):
    """Returns (job_result dict) — never raises."""
    out = {"job": job, "new": [], "green": None, "last": None, "urgent": None, "builds_seen": []}
    try:
        data = get_json(
            f"/job/{job}/job/{BRANCH}/api/json"
            f"?tree=builds[number,result]{{0,{MAX_BUILDS_PER_JOB + 5}}}"
        )
    except (urllib.error.URLError, urllib.error.HTTPError, json.JSONDecodeError, OSError):
        return out  # job missing / offline — silent
    completed = [b for b in data.get("builds", []) if b.get("result")]
    out["completed"] = [(b["number"], b["result"]) for b in completed]
    if not completed:
        return out
    completed.sort(key=lambda b: b["number"])  # oldest → newest
    last_cursor = cursor["jobs"].get(job)
    if last_cursor is None:
        fresh = completed[-SHALLOW_INIT:]
    else:
        fresh = [b for b in completed if b["number"] > last_cursor][-MAX_BUILDS_PER_JOB:]
    out["last"] = completed[-1]["number"]

    # Urgent split: newest completed is red AND its closest completed
    # predecessor was green AND the red is fresh (not yet harvested).
    # Reverse-search rather than [-2]: aborted/NOT_BUILT builds are filtered
    # out above, so adjacency in the list isn't adjacency in build numbers.
    newest = completed[-1]
    prev = next(
        (b for b in reversed(completed[:-1]) if b["number"] < newest["number"]), None
    )
    if (
        newest["result"] in RED
        and prev is not None
        and prev["result"] == "SUCCESS"
        and (last_cursor is None or newest["number"] > last_cursor)
    ):
        out["urgent"] = {"build": newest["number"], "result": newest["result"]}

    # Quiesce leg — edge only. Runs on EVERY fresh build regardless of result,
    # because the interesting cases are exactly the ones a success-only or
    # in-stage recorder cannot see: a build ABORTED mid-gate (superseded), and a
    # run that burned its full deadline without measuring. Both are data.
    if job == QUIESCE_JOB:
        seen = load_quiesce_seen()
        for b in fresh:
            rec = harvest_quiesce(b["number"], b["result"], seen)
            if rec is not None:
                append_quiesce(rec)
                seen.add(b["number"])

    budget_minutes, budget_concern = (
        declared_stage_budget() if job in _STAGE_BUDGET_JOBS else (None, None))
    for b in fresh:
        out["builds_seen"].append(b["number"])
        out.setdefault("sequence", []).append((b["number"], b["result"]))
        # Stage clock — every result, because the slow stages are exactly the ones in
        # FAILED/ABORTED builds that RED alone reads as a verdict and ignores as a cost.
        describe = _get_describe(job, b["number"]) if budget_minutes else None
        for f in _scan_stages_over_budget(job, describe, budget_minutes, budget_concern):
            out["new"].append({"build": b["number"], **f})
        if b["result"] == "SUCCESS":
            out["green"] = max(out["green"] or 0, b["number"])
        elif b["result"] == "ABORTED":
            try:
                budget = _scan_for_budget_timeout(get_console_tail(job, b["number"]))
            except (urllib.error.URLError, urllib.error.HTTPError, OSError):
                budget = None
            if budget is not None:
                out["new"].append({"build": b["number"], **budget})
        elif b["result"] in RED:
            for f in collect_build_findings(job, b["number"], taxonomy, describe=describe):
                entry = {
                    "build": b["number"],
                    "category": f["category"],
                    "ident": f["ident"],
                    "display": f["display"],
                    "class": f.get("class", "ci-failure"),
                }
                if f.get("concern"):
                    entry["concern"] = f["concern"]
                if f.get("durationMillis") is not None:
                    entry["durationMillis"] = f["durationMillis"]
                out["new"].append(entry)
    return out


def reconcile(results, cursor):
    """Apply harvest results to ledger + cursor. Returns (new_entries, bumped).

    Concurrency: SessionStart-hook and --wait invocations can overlap, and
    both do a load→modify→write cycle — serialized via an advisory flock.
    Crash-safety: ledger is written BEFORE the cursor deliberately. A crash
    between the writes re-harvests the same builds next run, which is
    idempotent (fp dedupe + the last_build guard prevent duplicate entries
    and double seen-bumps); the inverted order would permanently skip
    findings instead.
    """
    with cursor_lock(), ledger_lock():
        os.makedirs(os.path.dirname(LEDGER_PATH), exist_ok=True)
        merge_cursor(cursor)
        previous_jobs = dict(cursor["jobs"])
        entries = load_jsonl(LEDGER_PATH)
        by_fp = {e["fp"]: e for e in entries}
        new_entries, bumped = [], []
        now = datetime.now(timezone.utc).isoformat(timespec="seconds")
        for r in results:
            for f in r["new"]:
                fp = fingerprint(r["job"], f["category"], f["ident"])
                entry = by_fp.get(fp)
                if entry is None:
                    if len(new_entries) >= MAX_NEW_FINDINGS:
                        continue
                    entry = {
                        "ts": now,
                        "fp": fp,
                        "class": f.get("class", "ci-failure"),
                        "category": f["category"],
                        "job": r["job"],
                        "line": f["display"][:300],
                        "status": "open",
                        "seen": 1,
                        "first_build": f["build"],
                        "last_build": f["build"],
                        **({"concern": f["concern"]} if f.get("concern") else {}),
                        # A FIELD, never a fingerprint input (see _STAGE_BUDGET_LENS above).
                        **({"durationMillis": f["durationMillis"]}
                           if f.get("durationMillis") is not None else {}),
                    }
                    by_fp[fp] = entry
                    entries.append(entry)
                    new_entries.append(entry)
                elif f["build"] > entry.get("last_build", 0):
                    entry["seen"] = entry.get("seen", 1) + 1
                    entry["last_build"] = f["build"]
                    if f.get("durationMillis") is not None:
                        entry["durationMillis"] = f["durationMillis"]  # the latest build's clock
                    if entry not in new_entries:
                        bumped.append(entry)
            if r["builds_seen"]:
                cursor["jobs"][r["job"]] = max(
                    cursor["jobs"].get(r["job"], 0), max(r["builds_seen"])
                )
            if r["green"]:
                cursor["green"][r["job"]] = max(cursor["green"].get(r["job"], 0), r["green"])
            # Consecutive-green streak per job (the COMPUTABLE disappearance
            # evidence — build-number arithmetic lies across aborted gaps) and
            # the rolling result window (pass/unstable/fail ratio = the
            # agentic-developer loop's FLOOR rail).
            streaks = cursor.setdefault("green_streak", {})
            recent = cursor.setdefault("recent", {})
            for _n, res in r.get("sequence", []):
                if _n <= previous_jobs.get(r["job"], 0):
                    continue
                if res == "SUCCESS":
                    streaks[r["job"]] = streaks.get(r["job"], 0) + 1
                else:
                    streaks[r["job"]] = 0
                window = recent.setdefault(r["job"], [])
                window.append(res)
                del window[:-RECENT_WINDOW]

        # Deterministic lifecycle — no agent, no ceremony (spec §3.3):
        # confirmation-by-disappearance and recurrence-reopen are computable.
        confirmed, reopened, kept = [], [], []
        for e in entries:
            if e.get("class") == "ci-failure" and e.get("status") == "triaged":
                tab = e.get("triaged_at_build")
                if tab is not None and e.get("last_build", 0) > tab:
                    e["status"] = "open"  # recurred after the fix — it didn't take
                    reopened.append(e)
                elif (
                    tab is not None
                    and cursor.get("green_streak", {}).get(e.get("job", ""), 0) >= CONFIRM_STREAK
                ):
                    confirmed.append(e)  # decomposed — ledger line not kept
                    # Judgment was made ONCE at triage time: decompose_on_confirm
                    # means no museum-worthy lesson — the backlog entry deletes
                    # deterministically too. Otherwise the entry is reported for
                    # graduate-then-decompose.
                    bl = e.get("backlog")
                    if e.get("decompose_on_confirm") and bl:
                        try:
                            os.remove(os.path.join(PROJECT, bl))
                        except OSError:
                            pass
                    continue
            kept.append(e)
        entries = kept
        write_jsonl(LEDGER_PATH, entries)
        _write_cursor_locked(cursor)
        return new_entries, bumped, confirmed, reopened


def brit_build_ref_bin():
    return os.environ.get("BRIT_BUILD_REF_BIN") or shutil.which("brit-build-ref")


def jenkins_bridge_bin():
    selected = os.environ.get("JENKINS_BRIDGE_BIN") or shutil.which("jenkins-bridge")
    if selected:
        return selected
    candidate = os.path.join(os.environ.get("CARGO_POOL_ROOT", "/projects/.cargo-target-pool"),
                             "family", "dev", "jenkins-bridge", "dev", "debug", "jenkins-bridge")
    try:
        if not os.path.isfile(candidate):
            return None
        latest = subprocess.run(["git", "log", "-1", "--format=%ct", "--", "bridges/jenkins/src"],
                                cwd=PROJECT, capture_output=True, text=True, timeout=remaining(5), check=True)
        if os.path.getmtime(candidate) > int(latest.stdout.strip()):
            return candidate
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    return None


def observed_edge_only(graph, branch):
    """A feature run is read for its gate observation alone. Its other verdicts are not dev's."""
    if graph.get("branch") != branch:
        raise ValueError(f"the graph names branch {graph.get('branch')}, not {branch}")
    edge = graph["results"].get(OBSERVE_PIPELINE)
    if not edge or not edge.get("sponsoredGate"):
        raise ValueError(f"{branch} holds no gate observation")
    return {**graph, "executionOrder": [OBSERVE_PIPELINE], "results": {OBSERVE_PIPELINE: edge}}


def attest_waves(orch_result, cursor, force=False, branch=BRANCH):
    """Device-local verdicts and governed observations; either leg can catch up independently.

    Another branch numbers its runs from 1 again, so its caller passes a cursor it then discards."""
    out = {"attested": [], "observed": [], "deferred": []}
    # A stuck local binary must leave time for the hook to render and persist the memo.
    deadline = HOOK_DEADLINE - PERSIST_RESERVE_S if HOOK_DEADLINE is not None else time.monotonic() + 60

    def run(args, limit=60, **kwargs):
        left = min(deadline - time.monotonic(), remaining(limit))
        if left <= 0:
            raise TimeoutError("harvest attestation budget exhausted; retry next harvest")
        return subprocess.run(args, cwd=PROJECT, capture_output=True, text=True,
                              timeout=min(limit, left), **kwargs)

    def fetch_graph(n):
        try:
            # Jenkins names a multibranch job by its quoted branch, and that name is quoted again here.
            job = urllib.parse.quote(urllib.parse.quote(branch, safe=""), safe="")
            graph = get_json(f"/job/{ATTEST_JOB}/job/{job}/{n}/artifact/actual-build-graph.json")
            return graph if isinstance(graph, dict) else None
        except (OSError, ValueError):
            return None

    try:
        attested = cursor.setdefault("attested", {})
        observed = cursor.setdefault("observed", {})
        completed = sorted({n for n, _ in (orch_result or {}).get("completed", [])})
        if not completed:
            return out
        brit = brit_build_ref_bin()
        if brit is None:
            out["deferred"].append("brit-build-ref absent")
            return out

        # Standing is read once, before any wfapi request. Neither mint nor approval is ours.
        bridge = jenkins_bridge_bin()
        # The bridge takes one --root for its offer, its recipes and its flow store; that store is
        # the device's one store under the main checkout (placement design 2026-11-23 §2.3), so a
        # harvest from a linked worktree hands the bridge the main checkout, never the worktree.
        bridge_root = os.environ.get("JENKINS_BRIDGE_ROOT") or device_store_root(PROJECT)
        active = False
        if branch != BRANCH:
            pass  # the offer covers dev waves
        elif bridge is None:
            out["deferred"].append("observe deferred: jenkins-bridge not on PATH — no fresh dev-pool binary; just gate jenkins-bridge")
        else:
            try:
                status = run([bridge, "offer", "status", "--root", bridge_root, "--json"], limit=5)
                if status.returncode:
                    out["deferred"].append(status.stderr.strip() or "observe deferred: offer status unreadable")
                else:
                    offer = json.loads(status.stdout)
                    if offer.get("minted") != "yes":
                        out["deferred"].append(f'observe deferred: offer {offer.get("offer")} unminted — '
                                               f'jenkins-bridge offer mint --root {bridge_root}, then a distinct Steward\'s approving verdict '
                                               '(offer not minted/Proposed)')
                    elif offer.get("state") != "active":
                        missing = offer.get("missing") or status.stderr.strip()
                        out["deferred"].append(f'observe deferred: offer {offer.get("offer")} {offer.get("state")} — {missing}')
                    else:
                        active = True
            except (OSError, ValueError, subprocess.SubprocessError) as exc:
                out["deferred"].append(f"observe deferred: {exc}")

        # Attestation has priority. Already attested waves still owe an observation after
        # an offer becomes Active (or a transient observe refusal); the memos are separate.
        pending = [n for n in completed if force or str(n) not in attested]
        candidates = pending[:MAX_BUILDS_PER_JOB]
        if len(pending) > len(candidates):
            out["deferred"].append(f"{len(pending) - len(candidates)} wave(s) waiting for next harvest")
        if active:
            # Inspect all already-attested observation debt in the bounded listing. Missing
            # or queued edge records must not permanently occupy the ten observation slots.
            candidates += [n for n in completed if n not in candidates and str(n) in attested
                           and (force or str(n) not in observed)]
        graphs = {}
        for n in candidates:
            if not budget_available():
                out["deferred"].append("hook budget exhausted; retry next harvest")
                break
            graphs[n] = fetch_graph(n)
        eligible = {}
        for n, graph in graphs.items():
            if graph is None:
                out["deferred"].append(f"#{n}: graph unreadable")
                continue
            try:
                validate_graph(graph, n)
                if branch != BRANCH:
                    graph = graphs[n] = observed_edge_only(graph, branch)
                edge = graph["results"].get(OBSERVE_PIPELINE, {})
                if (active and (force or str(n) not in observed) and edge.get("buildNumber") is not None
                        and edge.get("result") in ATTESTED):
                    eligible[n] = edge["buildNumber"]
            except ValueError as exc:
                out["deferred"].append(f"#{n}: {exc}")
                graphs[n] = None
        if len(eligible) > MAX_BUILDS_PER_JOB:
            out["deferred"].append(f"{len(eligible) - MAX_BUILDS_PER_JOB} observation(s) waiting for next harvest")
            eligible = dict(list(eligible.items())[:MAX_BUILDS_PER_JOB])
        describes = {}
        for n in eligible:
            if not budget_available():
                break
            describes[n] = _get_describe(OBSERVE_PIPELINE, eligible[n])

        for n, graph in graphs.items():
            if graph is None:
                continue
            try:
                with tempfile.TemporaryDirectory() as tmp:
                    graph_path = os.path.join(tmp, "actual-build-graph.json")
                    with open(graph_path, "w", encoding="utf-8") as fh:
                        json.dump(graph, fh)
                    if force or str(n) not in attested:
                        result = run(["node", BRIT_ATTEST, "--json", graph_path],
                                     env={**os.environ, "BRIT_BUILD_REF_BIN": brit, "REPO_ROOT": PROJECT,
                                          "ATTEST_BUDGET_MS": str(max(1, int((deadline - time.monotonic()) * 1000)))})
                        report = json.loads(result.stdout)
                        if result.returncode or report.get("deferred"):
                            out["deferred"].extend(d["why"] for d in report.get("deferred", []))
                            if result.returncode:
                                out["deferred"].append(f"#{n}: attestation failed: {result.stderr.strip()}")
                        elif not report.get("commit"):
                            out["deferred"].append(f"#{n}: attestation report has no commit")
                        else:
                            attested[str(n)] = report["commit"][:12]
                            out["attested"].append(n)
                    if n not in eligible:
                        continue
                    describe = describes.get(n)
                    if describe is None:
                        out["deferred"].append(f"#{n}: edge #{eligible[n]} stages unreadable")
                        continue
                    wfapi_path = os.path.join(tmp, "wfapi.json")
                    with open(wfapi_path, "w", encoding="utf-8") as fh:
                        json.dump(describe, fh)
                    result = run([bridge, "observe", "--stages", wfapi_path, "--graph", graph_path,
                                  "--root", bridge_root, "--offer", OFFER_PATH, "--json"])
                    if result.returncode == 0:
                        outcome = json.loads(result.stdout)
                        memo = {"edge": outcome["build"], "process": outcome["process"],
                                "appended": outcome["appended"], "present": outcome["present"]}
                        observed[str(n)] = memo
                        out["observed"].append(memo)
                    else:
                        out["deferred"].append(result.stderr.strip() or f"#{n}: observe deferred (exit {result.returncode})")
                    # S1b hook point: resolve dev-landing@1 intent for graph["commitSha"],
                    # then append this device's Affirm/Dismiss. No intent resolver exists yet.
            except (OSError, ValueError, KeyError, subprocess.SubprocessError) as exc:
                out["deferred"].append(f"#{n}: {exc}")
    except Exception as exc:  # never break SessionStart, including malformed external records
        out["deferred"].append(f"attest deferred: {exc}")
    return out


def write_cursor(cursor):
    with cursor_lock():
        merge_cursor(cursor)
        _write_cursor_locked(cursor)


def _write_cursor_locked(cursor):
    # Caller owns cursor_lock through merge and replace. Each writer owns its temp file.
    fd, tmp = tempfile.mkstemp(prefix=".ci-cursor-", dir=os.path.dirname(CURSOR_PATH))
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            json.dump(cursor, fh, indent=1)
        os.replace(tmp, CURSOR_PATH)
    finally:
        if os.path.exists(tmp):
            os.unlink(tmp)


def validate_graph(graph, number):
    def build_id(value):
        return not isinstance(value, bool) and re.fullmatch(r"[1-9][0-9]*", str(value)) is not None

    if not isinstance(graph.get("commitSha"), str) or not re.fullmatch(r"[a-fA-F0-9]{40}", graph["commitSha"]):
        raise ValueError("invalid commitSha: full 40-hex SHA required")
    if not build_id(graph.get("buildNumber")) or int(graph["buildNumber"]) != number:
        raise ValueError("invalid buildNumber: must match requested wave")
    if not isinstance(graph.get("results"), dict):
        raise ValueError("invalid results: map required")
    order = graph.get("executionOrder", [])
    if not isinstance(order, list) or any(not isinstance(p, str) or not p for p in order):
        raise ValueError("invalid executionOrder")
    for pipeline, record in graph["results"].items():
        if not isinstance(record, dict) or not isinstance(record.get("result"), str) or record["result"] not in ATTESTED | {"DISPATCHED", "NOT_DISPATCHED", "NOT_BUILT", "ERROR", "SKIPPED"}:
            raise ValueError(f"invalid results.{pipeline}: result record required")
        if record.get("buildNumber") is not None and not build_id(record["buildNumber"]):
            raise ValueError(f"invalid results.{pipeline}.buildNumber")
        duration = record.get("duration")
        if duration is not None and (isinstance(duration, bool) or not isinstance(duration, (float, int)) or not 0 <= duration < float("inf")):
            raise ValueError(f"invalid results.{pipeline}.duration")
        if record.get("url") is not None and not isinstance(record["url"], str):
            raise ValueError(f"invalid results.{pipeline}.url")
        for field in ("closure", "outputDigest", "closureHit"):
            value = record.get(field)
            expected = bool if field == "closureHit" else str
            if value is not None and (not isinstance(value, dict) or any(not isinstance(v, expected) for v in value.values())):
                raise ValueError(f"invalid results.{pipeline}.{field}")


def render(results, new_entries, bumped, confirmed, reopened, as_hook, dispatch=False, waves=None):
    urgent = [r for r in results if r["urgent"]]
    parts, sys_parts = [], []
    if urgent:
        reds = "; ".join(
            f'{r["job"]}/dev #{r["urgent"]["build"]} {r["urgent"]["result"]} (was green)'
            for r in urgent
        )
        parts.append(
            f"[ci-harvest] FRESH REGRESSION on {reds} — this is now-work for the "
            f"session/operator (a recent push likely broke it), not a background-"
            f"triage item. Findings are ledgered for trail; investigate directly."
        )
        sys_parts.append(f"FRESH RED: {reds}")
    if new_entries:
        fps = ", ".join(e["fp"] for e in new_entries)
        lines = " | ".join(
            f'{e["fp"]} [{e["category"]}] {e["job"]}#{e["last_build"]}: "{e["line"][:90]}"'
            for e in new_entries[:5]
        )
        more = f" (+{len(new_entries) - 5} more)" if len(new_entries) > 5 else ""
        if dispatch:
            parts.append(
                f"[ci-harvest] {len(new_entries)} NEW CI finding(s) captured to "
                f".claude/data/ci-findings.jsonl — {lines}{more}. "
                f"DISPATCH (do not derail the current task): launch the "
                f"`ci-failure-triage` agent via the Agent tool with "
                f"run_in_background: true and the prompt 'Triage CI ledger "
                f"fingerprint(s) {fps} per your agent definition "
                f"(.claude/agents/ci-failure-triage.md). Your goal is the largest "
                f"genuine step toward stasis this run supports — canonicalize by "
                f"concern, land what is bounded, document live trajectories for "
                f"the rest.' Fall back to general-purpose with the same prompt if "
                f"the type is unavailable."
            )
            sys_parts.append(f"+{len(new_entries)} new finding(s) → ci-failure-triage dispatch")
        else:
            parts.append(
                f"[ci-harvest] {len(new_entries)} NEW CI finding(s) captured to "
                f".claude/data/ci-findings.jsonl — {lines}{more}. Captured for the "
                f"trail; NO action is being asked of this session. Raise it only if "
                f"the pilot's topic is already pipeline/CI work or a shift kickoff — "
                f"then triage is `ci-failure-triage` on fingerprint(s) {fps}, or "
                f"/delivery-stasis for the whole ledger."
            )
            sys_parts.append(f"+{len(new_entries)} new finding(s) captured (no dispatch)")
    if bumped:
        sys_parts.append(f"{len(bumped)} known finding(s) recurred (flake evidence)")
    if reopened:
        fps = ", ".join(e["fp"] for e in reopened)
        parts.append(
            f"[ci-harvest] {len(reopened)} triaged fix(es) RECURRED — reopened: {fps}. "
            f"The fix didn't take."
            + (" Re-dispatch ci-failure-triage for these."
               if dispatch else
               " Captured for the trail; act only if this session's topic is"
               " pipeline/CI work or a shift kickoff.")
        )
        sys_parts.append(f"{len(reopened)} triaged finding(s) recurred → reopened")
    if confirmed:
        graduate = [e for e in confirmed if not e.get("decompose_on_confirm") and e.get("backlog")]
        sys_parts.append(
            f"{len(confirmed)} fix(es) CONFIRMED by disappearance (green streak) → decomposed"
        )
        if graduate:
            paths = ", ".join(e["backlog"] for e in graduate)
            parts.append(
                f"[ci-harvest] confirmed-fixed backlog entr(ies) awaiting graduation "
                f"judgment before decompose: {paths} — graduate the lesson to the "
                f"anti-patterns museum if worthy, then delete the entry."
            )
    context = " ".join(parts) if parts else "; ".join(sys_parts)
    if waves:
        attested = waves["attested"]
        if attested:
            sys_parts.append(f"attested {len(attested)} wave(s) (#{attested[0]}…#{attested[-1]})")
        for observed in waves["observed"]:
            sys_parts.append(f'observed edge #{observed["edge"]} (+{observed["appended"]}/={observed["present"]}) {observed["process"]}')
        sys_parts.extend(waves["deferred"])
    if not parts and not sys_parts:
        return None
    if as_hook:
        return json.dumps(
            {
                "systemMessage": "ci-harvest: " + "; ".join(sys_parts),
                "hookSpecificOutput": {
                    "hookEventName": "SessionStart",
                    "additionalContext": context,
                },
            }
        )
    out = []
    if sys_parts:
        out.append("; ".join(sys_parts))
    out.extend(parts)
    return "\n".join(out)


def run_harvest(jobs, as_hook, dispatch=False):
    cursor = load_cursor()
    taxonomy = load_taxonomy()
    results = []
    new_entries, bumped, confirmed, reopened = [], [], [], []
    waves = {"attested": [], "observed": [], "deferred": []}
    try:
        # Retain each completed job even if a later read consumes the work budget.
        if HOOK_DEADLINE is not None:
            for job in jobs:
                remaining(1)
                results.append(harvest_job(job, cursor, taxonomy))
        else:
            results = read_many(lambda j: harvest_job(j, cursor, taxonomy), jobs)
        orch = next((r for r in results if r["job"] == ATTEST_JOB), None)
        if orch and budget_available():
            waves = attest_waves(orch, cursor)
        if budget_available() and any(r["job"] == DELIVERY_JOB and r["builds_seen"] for r in results):
            record_delivery_measures()
    except (OSError, subprocess.SubprocessError) as exc:
        waves["deferred"].append(str(exc))
    finally:
        # Switch to the final deadline during the reserved persistence/render leg.
        # All locks remain nonblocking. A busy writer retains authority; next hook retries.
        reserve_persistence()
        try:
            new_entries, bumped, confirmed, reopened = reconcile(results, cursor)
        except OSError as exc:
            waves["deferred"].append(f"cursor deferred: {exc}")
        rendered = render(results, new_entries, bumped, confirmed, reopened, as_hook, dispatch, waves)
        if rendered:
            print(rendered)
        elif not as_hook:
            watermark = ", ".join(f'{r["job"]}@{r["last"]}' for r in results if r["last"])
            print(f"ci-harvest: nothing new ({watermark})")
    return 0


def main():
    global HOOK_DEADLINE
    if "--hook" in sys.argv:
        HOOK_DEADLINE = time.monotonic() + max(0.001, float(os.environ.get("HOOK_BUDGET_S", "75")))
        signal.signal(signal.SIGALRM, budget_alarm)
        signal.setitimer(signal.ITIMER_REAL, max(0.001, HOOK_DEADLINE - time.monotonic() - PERSIST_RESERVE_S))
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--hook", action="store_true", help="SessionStart-hook JSON output")
    ap.add_argument("--attest", type=int, metavar="N", help="reach back to orchestrator wave N")
    ap.add_argument("--branch", metavar="NAME", help="with --attest: read run N of this feature job, not dev")
    ap.add_argument("--jobs", help="comma-separated job subset")
    ap.add_argument(
        "--dispatch",
        action="store_true",
        help="emit the ci-failure-triage dispatch imperative (topical surfaces only: "
             "pipeline/CI work, /shift kickoff, stasis sweep)",
    )
    args = ap.parse_args()
    jobs = [j.strip() for j in args.jobs.split(",")] if args.jobs else JOBS
    if args.branch is not None:
        if args.attest is None or args.hook:
            ap.error("--branch reads one run by hand: give --attest N, without --hook")
        if args.branch in ("dev", "main") or not re.fullmatch(r"[a-zA-Z0-9_./-]{1,200}", args.branch):
            ap.error("--branch names a feature job, never dev or main")
        waves = attest_waves({"completed": [(args.attest, None)]}, {}, force=True, branch=args.branch)
        print(render([], [], [], [], [], False, waves=waves))
        sys.exit(0 if waves["attested"] else 1)
    if args.attest is not None:
        cursor = load_cursor()
        waves = attest_waves({"completed": [(args.attest, None)]}, cursor, force=True)
        reserve_persistence()
        try:
            write_cursor(cursor)
        except OSError as exc:
            waves["deferred"].append(f"cursor deferred: {exc}")
        rendered = render([], [], [], [], [], args.hook, waves=waves)
        if rendered:
            print(rendered)
    else:
        run_harvest(jobs, as_hook=args.hook, dispatch=args.dispatch)
    return 0


if __name__ == "__main__":
    if "--hook" in sys.argv:
        try:
            main()
        except BaseException:  # noqa: BLE001 — never break session start
            # (BaseException: argparse SystemExit included)
            pass
        sys.exit(0)
    main()
