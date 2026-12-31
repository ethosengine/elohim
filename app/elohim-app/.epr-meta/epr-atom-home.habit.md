---
epr-habit-version: 1
id: epr-atom-home
invariant: >
  Every reachable EPR renders at /epr/{id} in one shell-owned frame — arrival where you
  actually came from, identity, a focal render shaped by format, the four legs in household
  words, and the commons around it — with no pillar chrome; an unreachable EPR renders the
  designed gate, never a wall and never the controls of a thing that cannot be seen.
status: green
active: false
checks:
  - "a2o @concern:epr-atom-home (genesis/a2o/features/content/epr-atom-home.feature — @browser-only @act:i; 7 frame scenarios live, 3 commons scenarios @wip for the commons plan; runnable locally against the shell on alpha data: cd app/elohim-app && pnpm start:alpha, then cd genesis/a2o && ELOHIM_CAP_OWNED_SUBSTRATE_STATUS=available E2E_DEVICE_MODE=playwright E2E_APP_URL=http://localhost:4200 E2E_DOORWAY_ALPHA=https://doorway-alpha.elohim.host npx cucumber-js --tags '@concern:epr-atom-home and not @wip')"
  - "pnpm look https://alpha.elohim.host/epr/evolution-of-trust (genesis/a2o) — the shot carries data-testid=epr-home and no viewer-back-home"
first_move: >
  Slice 1 of the spec: extract the renderer host from content-delivery into a shell-owned
  EprFocalComponent (count-neutral under the import ratchet), build EprHomeComponent with the
  frame and the four legs, switch the epr/:resourceId route, and land the step definitions so
  scenarios 1–6 drop @wip and this habit flips unwired → red → green on evidence.
refs:
  - "genesis/docs/superpowers/specs/2026-09-02-epr-atom-home-shell-component-design.md (the frame, the legs, the seams)"
  - "https://claude.ai/code/artifact/50e6f942-e332-43c4-b619-66f0a5d2ccb0 (design canvas, v2 community layer)"
  - "genesis/a2o/reports/look/epr-evolution-of-trust (the 2026-09-02 render of the misrouted surface)"
retire-when: >
  when the doorway's /epr resolver serves the same frame server-side (SSR frame with the same
  legs and gate) so that the shell component and the runtime path are one rendering path — the
  habit then describes the runtime, not an Angular component.
---
DELTA 2026-10-15 (LOCAL PROOF of Slice 4, stays GREEN on the fleet frame; the new scenarios need a
fleet run): the atom home subsumes the resource viewer (spec §11). Every Network/Attestations/
Governance/Content-tab concern lands in a leg; /resource/{id} redirects to /epr/{id} and the legacy
fragment is renamed to its leg. Branch feat/epr-home-subsumes-resource-viewer (69b7f2ea7..0b2a9eb04).
`just gate` in app/elohim-app green (lint, route + import rails, build, 4707 tests). a2o
@concern:epr-atom-home + @native-content-graph against the local shell on alpha data: 16 scenarios,
109/114 steps passed. Remaining reds are not the slice: the browser-error contract trips on the
unbuilt cache-core wasm (no wasm-pack in this workspace) and on doorway-alpha /hc/connect 502 for
signed-in Matthew (also on `/`); one Given fails because no seeded alpha path steps through
"manifesto". Renders: genesis/a2o/reports/look/epr-s4-{network,reading,phone,gate}. Codex reviewed
the design and the diff; a live render then caught three faults the unit tests missed (See also
read a list that ignores sourceId, NG0600 from a logging URL builder inside a computed, a 404 per
page from governance state). Flip of the new scenarios needs an app build on alpha and a run there.

DELTA 2026-09-11 (FLEET MEASURE, stays RED — one named failure left): a2o @concern:epr-atom-home run
against the deployed alpha (app build face02de, buildTime 2026-09-09T13:40:18Z) — three runs. Runs 1–2:
5 passed / 2 failed. The custody literal `"1 of 3"` in epr-atom-home.feature asserted live state (alpha
now says 3 of 3); replaced by a read of the doorway's own household report (06bafc316). Run 3: **6 passed /
1 failed, 46/46 steps passed**. The frame is proven on the fleet: `pnpm look` shot at
genesis/a2o/reports/look/epr-home-alpha-face02de (four legs, custody meter, address footer, no viewer
chrome; 0 pageErrors, 0 httpErrors). The one failure is the After-hook of "The learning app is one lens
away": the lamad bundle on alpha resolves a blob to http://localhost:8090/blob/sha256-c5dcc24c… (its
environment.client.storageUrl; ILamadStorageClient.getBlobUrl, blob-manager.service.ts:162) → browser
ERR_CONNECTION_REFUSED for every real visitor of a lamad path. Cure in flight (plan Task 18b: origin-
relative /blob/{hash} in doorway mode). Flip needs the app build that carries it + a 7/7 run — a build
number, not this note.

DELTA 2026-09-02b (LOCAL PROOF, stays RED until an app deploy renders it on alpha):
Slice 1 landed on dev (fb0117114 … cc9cbe385, plus the a2o retargets in flight):
EprHomeComponent owns /epr/{id}; EprFocalComponent extracted count-neutral (the
import ratchet's content-viewer edge went 2 → 1); the four legs, the designed gate,
arrival from the nav stack, "Your mark", "Open in Lamad" from generated all-bundle
claims, title + nav-stack self-recording, a claimed card for lens atoms. a2o
@concern:epr-atom-home: 7 passed / 0 failed against the local shell on live alpha
data (two consecutive runs; b8b30686a carries the tail). `just gate elohim-app`
green (AOT build + 4656 tests). Renders: genesis/a2o/reports/look/epr-home-{t4b,
t6c-path,light,phone,t3-gate}. The wave-2 app build (elohim/dev #1682) died on an
agent-pod flake before deploying; the flip to green needs a fleet render — a build
number, not this note.
---
DELTA 2026-09-02: declared RED on measured violation — `pnpm look https://alpha.elohim.host/epr/evolution-of-trust`
(genesis/a2o/reports/look/epr-evolution-of-trust) renders lamad's ContentViewer at the universal address:
viewer-back-home present, affinity/mastery controls above the content, tabs hiding the legs, and
/epr/concept-bidirectional-trust renders the full learner chrome for a node no peer holds. The a2o
concern is written (10 scenarios, all @wip); the shell component and step defs are Slice 1 of the spec.

DELTA 2026-09-11 (GREEN — fleet render): doorway-alpha.elohim.host serves build stamp 228fe686 (`/version.json`,
built 2026-09-11T16:19:03Z by elohim/dev #1706's build+alpha-staging stages; the run later failed on the APEX
leg, which does not touch alpha's served shell). `@concern:epr-atom-home and not @wip` against
E2E_APP_URL=https://doorway-alpha.elohim.host (playwright, read-only): **7 scenarios / 46 steps, all passed**
(`genesis/a2o/reports/epr-atom-home-fleet-228fe686.json`). The prior fleet measure at face02de was 6/7 with the
lamad blob resolving to localhost:8090; e09eec608 (origin-relative blob URLs in doorway/SSR) is the change
between them. Apex (elohim.host) still serves face02de with an unverified landing anchor — the same address
there renders the old shell; that is dataplane-convergence's red, not this habit's. The 3 commons scenarios stay
@wip for the commons plan.

NEXT 2026-09-12 (status unchanged — green on the frame, the commons layer is still the open half): the three @wip commons
scenarios are now named as five affordances, and they are this habit's commons checks — (1) the governance mark (the reach
this atom is at, the collective whose ruling set it, the doorway holding the projection contract), (2) the fair-trade receipt
(what was exchanged for this serve, and who was credited — holder and projector separately), (3) the redress entry, (4) feedback
that becomes a witnessed commitment with a due window (an owed response, not a hoped one), and (5) an interpretability surface
where the elohim explains with receipts and can act — all in the friend's voice, protocol form one request away
(.claude/memory/feedback_epr_chrome_is_the_trust_signal.md). They are the visible half of doorway-service's
`served-under-standing` habit (doorway/doorway-service/.epr-meta/served-under-standing.habit.md), whose invariant requires the
chrome to carry exactly these; that habit references them here rather than re-registering them, so this atom stays their one home.

DELTA 2026-12-30 (status unchanged): the reading shape gave an article's text 212px beside its contents menu on every wide
screen, and 180px under Focus. The text now has its own limit. The new scenario "On a wide screen an article keeps a comfortable
line beside its contents menu" failed on alpha as deployed (text 212px, menu 300px); against this change served locally on alpha
data its six steps passed, and the run's console check then failed on a script the local server had not built. Not yet run on alpha.

DELTA 2026-12-31 (status unchanged): the atom home was redrawn with the rest of the app on the shared graphos tokens. It keeps the
wide-screen reading rule of 2026-12-30: measured on a local build against recorded alpha answers, the text is 576 to 720px beside a
200px contents menu at 1280, 1440, 1920 and 2560px, on the page and under Focus. A concern whose sending failed now stays open with
its words; no send that succeeds has been seen in a browser, because the recording refuses writes. No a2o scenario was run on this
build, locally or on alpha.
