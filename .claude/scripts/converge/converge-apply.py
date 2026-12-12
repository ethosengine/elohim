#!/usr/bin/env python3
"""
Phase 3 of /converge: apply operator-approved per-theme proposals to canonical plans.

Reads per-theme proposal files at .eprfs/status/lenses/<date>/converge/<theme>-proposal.md.
For each entry marked `- [x] Accept`, performs the indicated edit on the canonical plan.

No edit kind writes a plan checkbox. Work is declared and reshaped by the `station-keeping`
verbs (`epr flow station add|retire`) and recorded as done only by `epr flow fulfill` (then a review,
via `valueflow-authoring`). Per accepted block:
  - station-add / station-retire: NOT executed here; the exact `epr flow station ...` command is
    printed for the operator (or a seat they name) to run.
  - propose-fulfil: not executed; the fulfil-then-review route is printed for the claimant.
  - mark-done / add-as-outstanding (retired): REFUSED, exit non-zero, with the verbs to use instead.
  - merge-redundant, remove-obsolete, surface-question: manual edits by the operator.

Usage:
    converge-apply.py [proposals-date]

If proposals-date is omitted, uses today's directory.
"""

from __future__ import annotations

import argparse
import re
import sys
from datetime import date
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
# Station six (2026-09-11): the dated-report tier moved out of `.claude/memory-kit/`.
# `_lib.paths.reports_root` is its ONE authority — resolve through it, never a literal.
if str(REPO_ROOT / ".claude" / "scripts") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / ".claude" / "scripts"))
from _lib import paths as _paths  # noqa: E402


# Each accepted block has form:
#   ### N. <kind> — <description>
#   ...
#   **Plan**: `path/to/plan.md`
#   **Edit**: ```diff or yaml-like with old/new
#   ...
#   **Evidence**: <citation>
#   - [x] Accept  <!-- id: <plan-path>:<edit-id> -->
ACCEPT_PATTERN = re.compile(
    r"- \[[xX]\] Accept\s*<!--\s*id:\s*([^\s]+):([^\s]+)\s*-->",
)
PLAN_PATTERN = re.compile(r"\*\*Plan\*\*:\s*`([^`]+)`")
EDIT_PATTERN = re.compile(
    r"\*\*Edit\*\*:.*?```(?:diff|edit)?\n(.+?)\n```",
    re.DOTALL,
)
KIND_PATTERN = re.compile(r"###\s+\d+\.\s+`?(station-add|station-retire|propose-fulfil|mark-done|add-as-outstanding|merge-redundant|remove-obsolete|surface-question)`?")


def find_section_around_accept(text: str, accept_pos: int) -> str:
    """Return the markdown section ending at the Accept line (back to last ###)."""
    section_start = text.rfind("\n### ", 0, accept_pos)
    if section_start < 0:
        section_start = 0
    section_end = text.find("\n---", accept_pos)
    if section_end < 0:
        section_end = len(text)
    return text[section_start:section_end]


REFUSAL = (
    "refused: '{kind}' wrote plan checkboxes and is retired. Name work with `epr flow station add|retire` "
    "(skill `station-keeping`); record it done only with `epr flow fulfill` by its claimant, then a review "
    "(skill `valueflow-authoring`)."
)


def _q(text: str) -> str:
    return "'" + text.replace("'", "'\\''") + "'"


def station_add_command(fields: dict[str, str]) -> str | None:
    target = fields.get("target", "").strip()
    title = (fields.get("title") or fields.get("new_item") or "").strip()
    if not target or not title or "\n" in title:
        return None
    cmd = f"epr flow station add {target} --title {_q(title)}"
    after = fields.get("after", "").strip()
    if after:
        cmd += f" --after {after.replace(' ', '')}"
    return cmd


def station_retire_command(fields: dict[str, str]) -> str | None:
    target = fields.get("target", "").strip()
    reason = (fields.get("reason") or fields.get("evidence") or "").strip()
    if not target or not reason or "\n" in reason:
        return None
    cmd = f"epr flow station retire {target} --reason {_q(reason)}"
    into = fields.get("into", "").strip()
    if into:
        cmd += f" --into {into}"
    return cmd


def fulfil_route(fields: dict[str, str]) -> str | None:
    target = fields.get("target", "").strip()
    if not target:
        return None
    return (
        f"claimant runs `epr flow fulfill --on {target} --report <path> --status DONE --session <id>`, "
        "then another session reviews (valueflow-authoring)"
    )


def parse_edit_block(section_text: str) -> dict[str, str] | None:
    """Pull out the YAML-like fields from an Edit block. Returns dict with kind/target/evidence/anchor/new_item."""
    em = EDIT_PATTERN.search(section_text)
    if not em:
        return None
    edit_text = em.group(1)
    fields: dict[str, str] = {}
    current_key = None
    buf: list[str] = []
    for line in edit_text.splitlines():
        m = re.match(r"^(\w+):\s*(.*)$", line)
        if m:
            if current_key:
                fields[current_key] = "\n".join(buf).strip()
            current_key = m.group(1).lower()
            buf = [m.group(2)]
        else:
            buf.append(line)
    if current_key:
        fields[current_key] = "\n".join(buf).strip()
    return fields


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("proposals_date", nargs="?", help="Date dir under .eprfs/status/lenses/ (default: today)")
    args = parser.parse_args()

    if args.proposals_date:
        proposals_date = args.proposals_date
    else:
        proposals_date = date.today().isoformat()
    converge_dir = _paths.reports_root(REPO_ROOT) / proposals_date / "converge"
    if not converge_dir.exists():
        print(f"error: converge dir not found: {converge_dir}", file=sys.stderr)
        return 1

    proposal_files = sorted(converge_dir.glob("*-proposal.md"))
    if not proposal_files:
        print(f"no proposal files in {converge_dir}")
        return 0

    proposed = 0
    skip = 0
    fail = 0
    for prop_file in proposal_files:
        text = prop_file.read_text(encoding="utf-8")
        for accept_match in ACCEPT_PATTERN.finditer(text):
            edit_id = accept_match.group(2)
            section = find_section_around_accept(text, accept_match.start())

            kind_m = KIND_PATTERN.search(section)
            if not kind_m:
                print(f"  skip [{prop_file.name}:{edit_id}]: kind not parseable")
                skip += 1
                continue
            kind = kind_m.group(1)

            fields = parse_edit_block(section) or {}

            if kind in ("mark-done", "add-as-outstanding"):
                print(f"  ✗ [{prop_file.name}:{edit_id}] " + REFUSAL.format(kind=kind))
                fail += 1
                continue
            if kind in ("station-add", "station-retire"):
                cmd = (station_add_command if kind == "station-add" else station_retire_command)(fields)
                if not cmd:
                    print(f"  skip [{prop_file.name}:{edit_id}]: {kind} needs target and its title/evidence")
                    skip += 1
                    continue
                print(f"  → [{prop_file.name}:{edit_id}] not run here; operator runs: {cmd}")
                proposed += 1
                continue
            if kind == "propose-fulfil":
                route = fulfil_route(fields)
                if not route:
                    print(f"  skip [{prop_file.name}:{edit_id}]: propose-fulfil needs a target")
                    skip += 1
                    continue
                print(f"  → [{prop_file.name}:{edit_id}] not run here; {route}")
                proposed += 1
                continue
            print(f"  skip [{prop_file.name}:{edit_id}]: kind '{kind}' is manual")
            skip += 1
            continue

    print()
    print(f"proposed (commands printed, nothing run): {proposed}")
    if skip:
        print(f"skipped: {skip}")
    if fail:
        print(f"refused: {fail}")
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
