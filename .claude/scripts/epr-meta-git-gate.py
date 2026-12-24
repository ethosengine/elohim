#!/usr/bin/env python3
"""Thin CLI for the harness-agnostic .epr-meta compose-gate — sibling to ci-ignore-projector.py.
All logic lives in _lib.epr_meta_git (tested under _lib/__tests__). Invoked by
.husky/{pre-commit,pre-push} and (later) a CI stage, so the SAME pure rule engine governs every
author's commit — Codex, Gemini, a human, or Claude driving git — not just Claude's tool edits.

Usage: epr-meta-git-gate.py [--staged | --range A..B] [--count-native]
Exit 0 = allow (advisories to stderr); 1 = block (deny, or ask without EPR_META_ACK=1).
Bypass: EPR_META_ACK=1 downgrades ask->allow for THIS gate; git --no-verify skips ALL hooks.

--staged also runs the commit-time formatting ratchet (policy commit-format-ratchet@1, validator
`epr:validator-staged-format`, engine _lib.epr_format via _lib.epr_meta_git.format_phase). That
phase judges the INDEX, never the worktree, and is folded into the exit code separately from the
two-host governance comparison: formatting drift is deny (EPR_META_ACK=1 does not waive it); a
missing formatter or an unmeasurable file is ask with its install cure. In --staged mode an
internal error refuses with a named cure instead of failing open — "we should never commit
unlinted code" (steward ruling 2026-10-30). --range keeps its fail-open posture.

--count-native adds one stdout line, `native evaluator answered for N of M changed files`, and changes
no decision. A file the native evaluator timed out or crashed on is otherwise silent unless it answered
for none: the landing checks (genesis/orchestrator/landing-checks.mjs) refuse a pair unless N is M.

Witnesses each changed file's decision to governance-findings.jsonl via the SAME
_lib.epr_meta.witness helper the Claude PreToolUse resolver drives (runtime="git-gate") — one
governance ledger, every author. Re-derives the per-file verdict sequence `_lib.epr_meta_git.run()`
computes internally (same functions, same order) so each file's `path` is available alongside its
Verdict for the witness `subject` — `run()`'s aggregate (exit_code, messages) return doesn't expose
that pairing, and this module is a thin CLI (real logic stays in _lib.epr_meta_git, untouched)."""
import json
import os
import sys
from pathlib import Path

_here = Path(__file__).resolve()
for _ in range(8):
    if (_here / ".claude" / "scripts" / "_lib").is_dir():
        sys.path.insert(0, str(_here / ".claude" / "scripts"))
        break
    _here = _here.parent

from _lib import epr_client  # noqa: E402
from _lib import epr_meta  # noqa: E402
from _lib import epr_meta_git  # noqa: E402

# Exit codes the native decision maps onto, mirroring epr_meta_git.decide's fold:
# refuse always blocks; refer blocks unless acknowledged; permit allows.
_NATIVE_BLOCKS = {"refuse", "refer"}
_NATIVE_DECISIONS = _NATIVE_BLOCKS | {"permit"}


def _witness_file(root: Path, path: str, verdict, *, ack: bool, evaluator: dict | None = None) -> None:
    """Witness ONE file's combined Verdict (or None) via the shared epr_meta.witness helper.
    Mirrors the resolver hook's decision mapping (epr_meta.decision_for), plus the git-only
    EPR_META_ACK downgrade: an acked ask is witnessed as permit + refer{reason: "acked"} — the ask
    still fired (that's recorded), the author/operator chose to proceed. A clean allow (verdict is
    None) is never witnessed — mirrors the resolver's no-rule-clean-allow silence."""
    if verdict is None:
        return
    if verdict.cls == "ask" and ack:
        epr_meta.witness(root, runtime="git-gate", gate="git-gate", subject=path,
                          decision="permit", cls="ask", rule_id=verdict.rule_id,
                          refer={"layer": "operator", "reason": "acked"}, checks=[verdict.reason],
                          evaluator=evaluator)
        return
    info = epr_meta.decision_for(verdict)
    epr_meta.witness(root, runtime="git-gate", gate="git-gate", subject=path,
                      decision=info["decision"], cls=info["cls"], rule_id=info["rule_id"],
                      refer=info["refer"], checks=[verdict.reason], evaluator=evaluator)


def _witness_format(root: Path, path: str, verdict, *, ack: bool) -> None:
    """Witness one formatting verdict with its git evidence (blob ids, tool, config identity)."""
    try:
        info = epr_meta.decision_for(verdict)
        decision, refer = info["decision"], info["refer"]
        if verdict.cls == "ask" and ack:
            decision, refer = "permit", {"layer": "operator", "reason": "acked"}
        checks = [verdict.reason]
        if verdict.evidence:
            checks.append("evidence: " + json.dumps(verdict.evidence, sort_keys=True, default=str))
        epr_meta.witness(root, runtime="git-gate", gate="git-gate-format", subject=path,
                         decision=decision, cls=verdict.cls, rule_id=verdict.rule_id,
                         policy_ref=f"{epr_meta_git.FORMAT_GATE_RULE}@1", refer=refer,
                         checks=checks)
    except Exception:  # noqa: BLE001 — witnessing must never break the gate
        pass


def main(argv: list[str]) -> int:
    ack = os.environ.get("EPR_META_ACK") == "1"
    # Best-effort: no error if absent, no validation — the actor plane is advisory here.
    session = os.environ.get("CLAUDE_SESSION_ID") or os.environ.get("ELOHIM_SESSION_ID") or None
    if "--staged" in argv:
        mode, rng = "staged", None
    elif "--range" in argv:
        i = argv.index("--range")
        mode, rng = "range", (argv[i + 1] if i + 1 < len(argv) else "HEAD~1..HEAD")
    else:
        print("usage: epr-meta-git-gate.py [--staged | --range A..B]", file=sys.stderr)
        return 0  # unknown invocation -> fail-open

    root = epr_meta.find_repo_root(Path.cwd())
    # The formatting phase reads the index first, before the governance phase's per-file reads.
    fmt_verdicts, fmt_notices = [], []
    if mode == "staged":
        fmt_verdicts, fmt_notices, _stats = epr_meta_git.format_phase(root)
        for path, v in fmt_verdicts:
            _witness_format(root, path, v, ack=ack)
    verdicts_by_path: list[tuple[str, object]] = []
    native_by_path: list[tuple[str, dict | None]] = []
    unread: set[str] = set()
    for path, status in epr_meta_git.changed_files(mode, rng):
        content = epr_meta_git.content_of(mode, rng, path)
        if content is None:
            unread.add(path)
        parent_exists = epr_meta_git.head_has_parent(mode, rng, path)
        write = epr_meta_git.build_write(path, status, content, parent_exists)
        verdicts_by_path.append((path, epr_meta_git.verdict_for(path, write)))
        native_by_path.append((path, epr_client.govern(
            root, path, write.get("content"), write.get("is_new", False),
            write.get("is_new_subdir", False), session=session)))

    native_lookup = dict(native_by_path)
    for path, v in verdicts_by_path:
        try:
            native = native_lookup.get(path)
            _witness_file(root, path, v, ack=ack,
                          evaluator=(native.get("evaluator") if native
                                     else epr_meta.evaluator_identity()))
        except Exception:  # noqa: BLE001 — witnessing must never break the gate
            pass

    code, msgs = epr_meta_git.decide([v for _, v in verdicts_by_path], ack=ack)

    # ── the native evaluator is the DECISION AUTHORITY ────────────────────────
    # This gate is the surface that covers EVERY author — Codex, Gemini, a human
    # driving git — which is the whole reason a native evaluator matters. Both
    # hosts evaluate each file; `epr` decides; a decision-level dispute is
    # recorded by name rather than resolved silently. Python's messages are kept
    # regardless, because three validators are scoped `python` by declaration
    # and their advisories exist nowhere else.
    py_by_path = dict(verdicts_by_path)
    ran, disputes, native_worst = 0, [], None
    for path, native in native_by_path:
        if native is None:
            continue
        ran += 1
        verdict = py_by_path.get(path)
        py_decision = (epr_meta.decision_for(verdict)["decision"] if verdict is not None
                       else "permit")
        rs_decision = native.get("decision")
        if py_decision != rs_decision:
            disputes.append(f"{path}: python={py_decision} vs rust={rs_decision} "
                            f"(rule `{native.get('ruleId')}`)")
            try:
                epr_meta.witness(root, runtime="git-gate", gate="git-gate", subject=path,
                                 decision=rs_decision, cls=native.get("winningClass"),
                                 rule_id=native.get("ruleId"),
                                 refer={"layer": "operator", "reason": "evaluator-disagreement"},
                                 evaluator=native.get("evaluator"),
                                 checks=[f"EVALUATOR DISAGREEMENT: python={py_decision} "
                                         f"vs rust={rs_decision}",
                                         f"disputed: {epr_meta.evaluator_identity()}",
                                         f"authority: {native.get('evaluator')}"])
            except Exception:  # noqa: BLE001 — witnessing must never break the gate
                pass
        # The frame line (advisory, never decisive): a values guard judged by a content-addressed
        # frame names that frame and its native classification CID. Exit code is untouched.
        for rv in native.get("verdicts") or []:
            evidence = rv.get("evidence") if isinstance(rv, dict) else None
            cid = evidence.get("classificationCid") if isinstance(evidence, dict) else None
            if isinstance(cid, str) and cid:
                frame_reason = str(evidence.get("reason") or rv.get("reason") or "").strip()
                msgs.append(f"[frame] {frame_reason} (rule `{rv.get('ruleId')}`, path {path}, "
                            f"classification {cid})")
        advisory_referral = (rs_decision == "refer" and native.get("winningClass") == "inject"
                             and native.get("referReason") == "stale-evidence")
        if rs_decision in _NATIVE_BLOCKS and not advisory_referral and not (rs_decision == "refer" and ack):
            native_worst = "refuse" if rs_decision == "refuse" else (native_worst or "refer")
            msgs.append(f"[{rs_decision}] (native) {native.get('reason')} "
                        f"(rule `{native.get('ruleId')}`, path {path})")

    if "--count-native" in argv:
        # An answer about a file whose content could not be read is no answer about that file.
        answered = sum(1 for path, native in native_by_path if path not in unread
                       and isinstance(native, dict) and native.get("decision") in _NATIVE_DECISIONS)
        print(f"native evaluator answered for {answered} of {len(native_by_path)} changed files")
    if ran == 0 and native_by_path:
        msgs.append(epr_client.DEGRADED_NOTICE)
    for dispute in disputes:
        msgs.append(f"[.epr-meta] EVALUATOR DISAGREEMENT — {dispute}. The native evaluator is the "
                    f"decision authority; the dispute is recorded to the governance ledger. Two "
                    f"hosts must derive the same decision from the same manifest.")
    if native_worst is not None:
        code = 1

    # Formatting is folded in AFTER the native fold: a native permit never clears it.
    fmt_code, fmt_msgs = epr_meta_git.decide([v for _, v in fmt_verdicts], ack=ack)
    msgs.extend(fmt_notices)
    msgs.extend(fmt_msgs)
    if fmt_code:
        code = 1
        msgs.append("[.epr-meta] commit refused by the formatting ratchet (commit-format-ratchet@1). "
                    "The INDEX is judged: format the named files, review, and `git add` them; "
                    "nothing was rewritten or re-staged for you.")

    for m in msgs:
        print(m, file=sys.stderr)
    return code


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except SystemExit:
        raise
    except Exception as e:  # noqa: BLE001
        print(f"epr-meta-git-gate internal error: {type(e).__name__}: {e}", file=sys.stderr)
        if "--staged" in sys.argv[1:]:
            # Never commit unchecked: the formatting phase is part of --staged. Named cure.
            print("epr-meta-git-gate: commit REFUSED because the gate could not complete. Cure: "
                  "restore the tracked gate files (`git checkout -- .claude/scripts .husky`) and "
                  "re-run; to commit anyway bypass all hooks with `git commit --no-verify`.",
                  file=sys.stderr)
            sys.exit(1)
        sys.exit(0)  # --range (pre-push) keeps its fail-open posture
