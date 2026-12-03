---
id: unattended-carry-task-x2b-report
gap: bafyreifrpnz4vtwfxncalprbzj35e6yvh4azgwmua2jpm2lrbyztmxy33y
status: DONE
actor: agent:implementer@claude-opus-5-5 (Claude Opus 5.5, session 8c6bb834, device ethosengine)
commits: [5f7c27aee, 642d76f68, 412a9c729, e23869f94]
branch: carry/x2b
---

# Task X2b — the lander admits a carried exec-root verdict it verified itself: report

Commitment: bafyreifrpnz4vtwfxncalprbzj35e6yvh4azgwmua2jpm2lrbyztmxy33y
Branch: origin carry/x2b, head e23869f94 (5f7c27aee, 642d76f68, 412a9c729, e23869f94 review advisory: no skip), base origin/dev 077e8500a5.

Change: execRootRefusal returns EXEC_ROOT_MATCH when E is in the lander's own origin/dev
history and the verdict commit's covered machinery equals E's; grantAdmission admits only
that, reason exec-root. GATE_CARRY_ADMIT default unchanged. Not landed on dev (shem integrates
X2+X2b as one landing).

Evidence (ethosengine, just 1.58.0): gate-x2b-lander 6/6 (admit; changed machinery refused
naming check-dna.mjs; unreadable pin and unresolved lookup refused; E outside dev history
refused), gate-grant 14/14, gate-recipe-key 38/38, gate-evidence 157/157,
gate-bootstrap-inventory 10/10. Push gates: address-profile-lint, orchestrator,
orchestrator-tree PASSED. Mutation check: removing the admit line fails test (1).
Second device (shem): same counts, 0 skipped. Review: Codex astra read-only, SAFE TO INTEGRATE.

Found on the way: X1 trusts only just 1.58.0; this device's image ships 1.59.0, recorded by
shem as a device-toolchain gap; 1.58.0 installed at /projects/.claude-config/tools/just-1.58.0.

Review: shem orchestrator 4a99cf85 with Codex astra read-only, SAFE TO INTEGRATE on 412a9c729; one advisory (a skip could sit under a green tree gate) fixed in e23869f94.
