---
id: "backlog-newcomer-first-contribution-friction"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "What a newcomer's clean machine ran into, and which native piece would remove it"
slug: "newcomer-first-contribution-friction"
written: "2026-12-30"
author: "human:matthew's session on ThinkPad"
status: "proposed"
priority: "high"
area: "developer experience"
tags: [onboarding, newcomer, dogfooding, native-substrate]
---

# What a newcomer's clean machine ran into

The steward's aim, 2026-12-30: dogfood the native developer experience "from install to first
contribution", so that "a one click or one command setup.sh … brings a collaborator onboard". On the
findings below: "All this friction your feeling... Will be resolved by elohim protocol native
substrate.. that info is gold.. for revisiting". This entry keeps them for that revisit.

**How it was measured.** A clean `ubuntu:26.04` container on ThinkPad, an ordinary user, no
credentials, no Rust, the public repository at `ebecec857`. The README's steps were followed as
written. The fork was a bare repository inside the container. Steps that would compile Rust were not
run, so the full-stack route is not measured here.

**The wanted experience** is `genesis/a2o/features/devflow/newcomer-first-contribution.feature`.

## The frictions

| # | What happened | Why | Now | The native piece that would remove it |
|---|---|---|---|---|
| 1 | The README's shortest path failed at its second step (`esbuild: not found`), then on missing types | pnpm drops the whole `.npmrc`, with a warning, when `${NPM_TOKEN}` is unset, and with it `shamefully-hoist` | `setup.sh` sets it. The durable line belongs in `pnpm-workspace.yaml`, which selects an Edge deploy, so it waits for the next deliberate roll | None: this is our own configuration. A client that reads public packages from a peer should need no token at all |
| 2 | The app did not build: `elohim-core` had no `dist` | Shared elements are built by CI and by `just dev prep`, and the README named neither | `setup.sh` builds four packages, 30 to 40 s | Built parts drawn by content address from a peer that has already built them |
| 3 | The README asked for Rust and `wasm-pack` to see a web page | The browser cache module is compiled locally, though the app has a TypeScript version to fall back on | `setup.sh` leaves it out | The compiled module fetched as an artifact, as CI already does from Harbor |
| 4 | Ubuntu's own Node is 22; the app needs 24.15 or later | A distribution moves more slowly than the project | `setup.sh` keeps its own verified copy | A declared toolchain held by content: habit `builds-take-nothing-ambient` |
| 5 | `git commit` was refused: PyYAML is missing | The commit hook resolves the formatting policy in Python when `epr` is absent | Partly the bare container: Ubuntu's own `python3-yaml` package supplies it, and with it the commit succeeds. `setup.sh` names the package when it is absent | `epr` present on arrival, so that one evaluator judges. It is not published for a stranger today (row 8) |
| 6 | `just gate` on a one-line change to a web page was refused: the pinned Rust toolchain is missing | The gate runner requires the toolchain for every project, before it asks whether the project uses it | Open | The gate as a task that declares its own inputs: stations `Toolchain-declared` and `Compiler-on-ark` |
| 7 | `git push` to the newcomer's own fork was refused: the brit, rakia and sophia submodules are absent | With no change list to judge by, the hook requires all three. `rakia` is a private repository, so an outsider cannot satisfy it | Open | Partly: a pin attested by a signed verdict needs no source. Whether `rakia` is public is the steward's decision, not a mechanism |
| 8 | None of `epr`, `ark`, `berth` can be installed by a stranger | No public release and no instructions | Open | A release verified against a steward's pin (arrival ruling R5), then drawn from peers |
| 9 | Offering the change still means a GitHub account and a pull request | Peer landing covers one steward's own devices | Open | Contribution between two people under consent: "another developer joins" in the plan named below |
| 10 | The home page's first button, "Start the journey", opened "Page not found" | Learn is a separate bundle that a doorway serves beside the app; the development server knew only the app | `proxy.conf.alpha.mjs` passes `/lamad` and `/chrome` to alpha, so a newcomer sees the published Learn. Changing Learn itself still needs its own server, which `setup.sh` does not start | A local doorway that serves both bundles by content address, as this device's own service does |

Rows 5 to 7 are one finding seen three times: **the guards assume a member's device.** On a machine
with no device identity each stops the work, where it could name what it did not check and who will.

## What the native substrate does not settle by itself

- Row 1 is ours to correct whatever carries the packages.
- Row 7 needs a decision about `rakia`, or a hook that does not ask an outsider for it.
- Someone without the substrate has to get the first piece of it from somewhere. `setup.sh` is that
  first piece for now. It should shrink as rows 2, 3, 4 and 8 are met, until it fetches one verified
  binary and asks a peer for the rest.

## What was reached

With `setup.sh`: the landing page with live alpha content 99 to 109 s after the clone (four runs), 7 to 13 s
for a second set-up, no `sudo`, no Rust, nothing written outside the clone and the usual per-user
tool directories. Cloning took 30 to 35 s more. The whole of it used 2.3 GB, and another
address of the same machine was refused. A first commit works with `python3-yaml` present. The check
and the push (rows 6 and 7) do not work yet.

## Related

- `arch-native-dev-plane-backlog` row 24 points here.
- `self/laptop-onboarding-friction` at `d67076a37`, not on `dev`: "From one device to distributed
  developer participation". It holds the vision this measures: the public library as the front door,
  and "the long-term entry point is one click".
- `genesis/data/timeline/backlog/harbor-registry-spof.md`: the npm mirror for row 2's packages.
- `elohim/ark/.epr-meta/builds-take-nothing-ambient.habit.md`: rows 4 and 6.

## Close when

The third scenario of the story passes in a clean container, by an outsider's account, and each open
row above names what removed it.
