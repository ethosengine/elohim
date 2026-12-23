---
epr-habit-version: 1
id: builds-take-nothing-ambient
invariant: >-
  A build that ark runs declares every input it takes from outside its source tree: the
  compiler, the packages and what the packages' build scripts read. Each is named by content
  and is already held on the device before the build starts. When one is absent the build
  refuses before it starts and names the cure. No check, hook, gate or build acquires one:
  acquiring is a separate act that a person or a declared arrival step asks for, and it draws
  from the person's own devices before it asks a vendor.
status: unwired
active: false
checks: []
first_move: >-
  Refuse: the formatter lookup, the gate key and the push hook answer an absent toolchain by
  refusing, never by letting rustup download it. Its regression test is the first runnable
  check of this habit; this atom moves from unwired to red when that test is on dev.
guard: >-
  (1) A lookup can be an acquisition: rustup, npx and pnpm each fetch on a plain read.
  (2) A declaration is not enforcement. Ark scrubs environment variables and has no file or
  network isolation, so "nothing ambient" is proved only by a run with the network refused.
  (3) A file that is present is not a file that is right: rustup calls an altered compiler
  unchanged, so a record may name a toolchain's content only after that content was compared.
  (4) No acquisition path enters ark. It checks and refuses; it never fetches, installs,
  selects or deletes a member.
  (5) One reader stands outside the ark on purpose. The peer daemon must read the real machine and
  the ark itself, because an ark cannot vouch for itself and a declared machine is a guess. Those
  reads are observations from a declared list, never build inputs, and they stay on the device.
refs:
  - "plan: genesis/docs/superpowers/plans/2026-12-22-ark-supplies-the-build-plan.md"
  - "design: genesis/docs/superpowers/specs/2026-09-02-compute-envelope-tevah-design.md section 9 (the envelope grows no pull path)"
  - "design: genesis/docs/superpowers/specs/2026-11-10-host-compatibility-foundation-design.md (the build closure)"
  - "finding: genesis/data/timeline/backlog/steward-device-arrival-open-items.md, Row 133, delta of 2026-12-22 (lands with Refuse)"
retire-when: >-
  when every build on a steward's device runs inside an envelope that refuses the network and
  every undeclared read by construction, so that an ambient input cannot occur and needs no check.
---
DELTA 2026-12-22: declared unwired and inactive. The steward asked for "that plan for ark... so it has it's own logical stations to completed to fullfill that epic", and set its aim: "we should eventually provide the lowest level primitives we're getting from cargo". No evidence yet. A toolchain study on ThinkPad the same day installed repacked components offline from a `file://` directory, and saw a wrong byte and a missing archive each refused; real vendor archives were not used, and the study's records are only in that session.
DELTA 2026-12-23: first evidence for Refuse, reported by the session on Shem and not seen here. At 60f5dcdf8, with an empty `RUSTUP_HOME` and an unreachable download server, `rust-style.sh` refused and `just gate cargo-bridge` ended with exit 1, naming the missing toolchain; the directory stayed empty. Two entry points only, on one device: the status stays unwired.
