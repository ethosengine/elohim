---
id: "backlog-harbor-registry-spof"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Harbor registry is a single point of failure for all CI — add multi-replica or cached-image fail-over"
slug: "harbor-registry-spof"
written: "2026-06-02"
author: "cartographer"
status: "proposed"
priority: "high"
area: "CI/infra"
recurrence: 3
source_shifts:
  - "2026-04-28"
  - "2026-05-30"
  - "2026-06-07"   # Nexus npm-proxy 401 + missing .happ on jammed PVCs — see ci-nexus-harbor-pvc-jam-incident.md
domain: "operator"
relatedNodeIds:
  - "memory:feedback_check_helm_chart_status_before_runbooks"
  - "memory:project_ci_storage_topology"
tags: [ci, infra, harbor, registry, spof, operator-domain, recurring]
shift_objective: |
  The Harbor registry is a single point of failure for the entire CI substrate: when Harbor
  is unhealthy (ImagePullBackOff, storage EIO) every pipeline that pulls a builder or runtime
  image halts, and there is no self-heal — builds simply wedge until the operator intervenes.
  Three outages are recorded: 2026-04-28 (ImagePullBackOff cascade), 2026-05-30 (the SSR alpha
  deploy BLOCKED on Harbor registry storage EIO, so a delivery and not just a build) and
  2026-06-07 (Nexus 401 on npm installs). What each supplier stops, and the cheapest cures, are
  in the section dated 2026-12-30.
  Resolve the SPOF: multi-replica Harbor (HA registry) and/or a cached-image fail-over so a
  pull can fall back to a mirror / local cache when the primary is down, plus a health signal
  that surfaces Harbor degradation BEFORE a pipeline wedges on it. This is operator-domain
  cluster/infra work — surface the failure mode and the design options; the operator owns the
  topology change. Done when a single Harbor instance going unhealthy no longer halts all CI,
  and the degradation is observable rather than discovered via ImagePullBackOff.
---

# Harbor registry single-point-of-failure — multi-replica or cached-image fail-over

## Why this matters

Operator-domain (registry topology is a cluster change the agent cannot make). The
recurrence — and the fact that the 2026-05-30 instance blocked an actual delivery (SSR alpha
deploy on storage EIO, `cf53a76c2`) rather than just a build — is what promotes this from a
one-off incident to a standing risk worth a backlog slot.

**Scope is the registry substrate, not just Harbor.** The 2026-06-07 recurrence (third)
showed the SAME failure shape extends to the **Nexus npm proxy**, not only the Harbor OCI
registry: on jammed PVCs Nexus returned `401 Unauthorized` on `pnpm install` package fetches
(elohim `Install Dependencies` FAILURE) while the artifact path starved the edge build of its
`.happ` (elohim-edge "hApp artifact not found"). One outage, two registries, multiple wedged
pipelines, no self-heal — exactly this entry's SPOF shape. See the incident triage entry
`ci-nexus-harbor-pvc-jam-incident.md` for the per-build evidence. Treat "registry SPOF" as
covering both Nexus (npm/proxy) and Harbor (OCI) — they shared the PVC-backed substrate at the time.

**Corrected 2026-12-30.** Two parts of the paragraph above describe June and not today. Public
npm packages stopped going through Nexus on 2026-07-30: they now come from npmjs, and Nexus
serves only our own packages (`.npmrc:8-21`), so a Nexus outage no longer fails a public package
fetch. It still stops our own packages, as the table below shows. After the June incident the operator reported moving Harbor and Nexus to stable EBS
volumes (`ci-nexus-harbor-pvc-jam-incident.md:124`); where they stand today was not checked.

## The failure shape

- Harbor goes unhealthy: backing storage EIO, or the registry pod itself unschedulable.
- Every pipeline that pulls an image from Harbor (builders, runtime base images) enters
  ImagePullBackOff and wedges. No retry path recovers it; no replica absorbs the load.
- There is no early signal — the first symptom is a stalled pipeline, not a degraded-health
  alert, so the operator finds out by triaging a wedged build.

## Shape of the fix (operator-owned topology)

Items 1 and 2 need the cluster operator. The section dated 2026-12-30 lists cheaper steps,
several of which are ordinary changes in this repository.

1. HA Harbor (multi-replica registry) and/or a pull-through mirror / local image cache so a
   pull can fail over when the primary is degraded.
2. A health signal that surfaces Harbor degradation (storage EIO, pod NotReady) ahead of the
   pipeline wedge, so the operator acts before CI halts.
3. Check upstream chart status before reaching for the Bitnami Harbor chart
   (`feedback_check_helm_chart_status_before_runbooks`).

## 2026-12-30: what stops when each supplier is down

To list what our build files take from each supplier, run `node scripts/ci/registry-map.mjs` from
the repository root (`--json` gives every row). It reads the files that git tracks, uses no network and
writes nothing.

These rows belong to row 5 (artifact custody) of
`genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md` and are input for
the station (a tracked piece of work) `blob-durability/Package-recovery`. That station is done when
a clean CI worker restores a pinned package from peers. These rows do not show that anything can be
restored, so they do not complete any of it.

How to read the table:

- It was read from the tree at `5663544ea`, then corrected for cures 2 and 4 on branch
  `nexus-and-fonts`, which has not landed: until it does, dev still downloads the fonts and still
  reads an unreachable Nexus as "not published". Line numbers are those of the branch.
- No outage was simulated in Jenkins, so no row is "tested". "Read" means the code says so.
  "Observed" means a recorded incident showed it.
- The orchestrator is the Jenkins pipeline that starts the others. When it stops, it
  starts none of them.
- The steward is the person who decides for this repository. The Steward pipeline builds the desktop
  app, and only a person starts it.
- Local gates are the checks a developer runs on their own machine with `just gate`.
- "Warm" means the node or volume already holds the item. "Cold" means it must be fetched.
- Backlog files are named without their folder, which is this one.
- Services already running are not touched by a stopped build. A pod that restarts is another
  matter, and the Harbor, Docker Hub and ghcr.io rows say so.
- When a pipeline fails, the orchestrator skips, in that run, every pipeline that depends on it. App
  waits for Sophia and Edge, Genesis for Edge and App, Edge for DNA. "Keeps working" assumes that no
  such pipeline failed in the same run (`genesis/orchestrator/Jenkinsfile:898-920`).
- "Reused from Harbor" means that the inputs of an Edge image did not change and that it was built
  from one of the last 200 commits of dev. The Edge checkout fetches no more history than that, so an
  image from an older commit is built again
  (`scripts/ci/harbor-oracle.sh:94`, `elohim/holochain/Jenkinsfile:2953`).
- "Old images" are the Edge node image and the hApp installer image. Every normal Edge run builds
  both, before it pushes or deploys anything, and stops if either build fails
  (`elohim/holochain/Jenkinsfile:3191-3285`). The switch `SKIP_LEGACY_IMAGES` is off by default, and
  the orchestrator sets it only for runs that check and do not deploy
  (`genesis/orchestrator/Jenkinsfile:1621-1623`).
- Every normal Edge run also builds two relay images, which take base images from Docker Hub, crates
  from crates.io and packages from apt. If that build fails, the run goes on and the relay pods keep
  the image they have, so the rows leave it out (`elohim/holochain/Jenkinsfile:3155-3164`,
  `doorway/iroh-relay/Dockerfile:30-50`, `doorway/relay-addr-beacon/Dockerfile:11-36`).
- `oras` copies files to and from an image registry.

The main finding: Harbor is not the only single point of failure. On an automatic run of dev or main
the orchestrator needs eight suppliers before it starts any other pipeline: Harbor, Docker Hub, GitHub
git, Debian packages, static.rust-lang.org, crates.io, Nexus cargo and Jenkins, where it reads and
saves its own files. crates.io and Nexus cargo drop out when its saved Rust style checker can be
reused. A warm node can cover the Docker Hub image that its build pod names.

| Supplier | What stops | What keeps working | Fallback | Basis |
|---|---|---|---|---|
| Harbor | Every pipeline, before its first stage: each build pod uses a `:latest` image from Harbor and must ask Harbor for it at every start. If Harbor fails later in a run, the image pushes fail, and so does the Edge storage build, which needs the conductor image. A storage, conductor, doorway, relay or App site pod that restarts cannot start. | Running pods. Local gates. | None. A copy on the node does not help, because the pull policy `Always` must reach the registry. | Observed: 2026-04-28 and 2026-05-30, recorded above. Read: `genesis/orchestrator/Jenkinsfile:2911-2915`, `Jenkinsfile:1204-1207`, `elohim/holochain/Jenkinsfile:2724-2727`, `elohim/holochain/dna/Jenkinsfile:297-304`, `genesis/Jenkinsfile:1373-1389`, `sophia.Jenkinsfile:90`, `scripts/ci/build-storage-image.sh:58-77`, `genesis/orchestrator/manifests/humans/_edgenode-consolidated.template.yaml:238-239`, `genesis/orchestrator/manifests/humans/_edgenode-conductor.template.yaml:281-282`, `genesis/orchestrator/manifests/doorway/alpha.yaml:211-212`, `genesis/orchestrator/manifests/doorway/alpha.yaml:1020-1021`, `genesis/orchestrator/manifests/elohim-app/alpha.yaml:32-33` |
| Docker Hub | On a cold node: the orchestrator, App, Edge, Storybook and Sophia pods, and a MongoDB, NATS or coturn relay pod that starts there. On any node: every normal Edge run, because it builds the old installer image before any push or deploy. The App site image, so the App run fails after it has delivered its bundles. The Storybook image. A conductor pod that restarts, because it uses `alpine/socat:latest`. | On a warm node: App build, tests and bundle delivery; Sophia. The DNA, Genesis, eprfs and epr pods name no Docker Hub image, but the Jenkins agent image, which Jenkins adds to every pod, is not named in this repository. | None for a normal Edge run. Reusing its main images from Harbor does not help, because the installer image is always built. The build does not use base images held by the node. | Observed: Edge #1078, `ci-edge-dockerhub-base-layer-tls-timeout-transient.md:53-74`. Read: `genesis/orchestrator/Jenkinsfile:2891`, `Jenkinsfile:1228`, `Jenkinsfile:1890-1912`, `app/elohim-app/images/Dockerfile:5`, `app/elohim-library/images/Dockerfile:6`, `elohim/holochain/Jenkinsfile:3240-3285`, `elohim/holochain/edgenode/scripts/Dockerfile:10`, `genesis/orchestrator/manifests/infra/prod-mongodb.yaml:87`, `genesis/orchestrator/manifests/infra/prod-nats.yaml:67`, `genesis/orchestrator/manifests/infra/alpha-coturn-shem.yaml:302`, `genesis/orchestrator/manifests/humans/_edgenode-conductor.template.yaml:452` |
| ghcr.io | Every normal Edge run, because it builds the old Edge node image before any push or deploy. A conductor pod that starts on a node without the `oras` image. | Every pipeline except Edge. | For the conductor pod, a warm node, because the `oras` tag is fixed. For the Edge run, none. | Read: `elohim/holochain/Jenkinsfile:3191-3236`, `elohim/holochain/edgenode/Dockerfile:10`, `genesis/orchestrator/manifests/humans/_edgenode-conductor.template.yaml:238` |
| GitHub git | Every checkout, so every pipeline. Landing on dev. The Nix inputs of the DNA, Steward, eprfs and epr builds. A slow link is enough to stop the App pipeline, because it clones the full history. | Local gates. | None. | Observed: App #1750 and #1751 and Edge #1566, `ci-app-full-clone-under-degraded-github-egress.md:30-39`. Read: `Jenkinsfile:1304-1315`, `genesis/orchestrator/Jenkinsfile:3046`, `elohim/epr/flake.nix:17-19` |
| GitHub releases | Every Steward build, which downloads `linuxdeploy` and its plugin. The Edge doorway image when it is built again (a prebuilt V8 library of about 190 MB). The eprfs tests (the `just` tool). App, Edge, DNA and Steward steps that need `oras`, if their image lacks it. | The Edge storage image, which has no V8. The doorway image, when reused from Harbor. The eprfs lint stage. | None beyond retries to the same address. Not known: whether the CI images hold `oras`, and whether `wasm-pack` in the DNA build downloads a helper from here or from crates.io. | Read: `steward/device/Jenkinsfile:481-482`, `doorway/doorway-service/Dockerfile:13-18`, `elohim/elohim-storage/Dockerfile:115-118`, `elohim/eprfs/Jenkinsfile:161-171`, `Jenkinsfile:1438-1448`, `elohim/holochain/dna/Jenkinsfile:1093-1104`, `elohim/holochain/dna/Jenkinsfile:616` |
| crates.io | The orchestrator's Rust style check, so every pipeline, when no saved checker fits. The eprfs and epr builds, which start with no cargo volume. Every Steward build, even with its cargo volume: its `Cargo.lock` is not committed, so it must ask the index which versions to use. Edge doorway and storage images when they are built again. | The DNA build, for crates already on its cargo volume, unless `wasm-pack` needs a download (not known, see GitHub releases). Local gates with a warm cargo cache. Edge images reused from Harbor. | The saved checker, kept as a Jenkins artifact, when its key matches. | Read: `genesis/orchestrator/rust-style-ci.sh:140-170`, `genesis/orchestrator/Jenkinsfile:2864`, `elohim/eprfs/Jenkinsfile:54-71`, `steward/device/.gitignore:7`, `steward/device/src-tauri/Cargo.toml:18-30`, `steward/device/Jenkinsfile:535`, `elohim/holochain/dna/Jenkinsfile:327-331` |
| Nexus cargo | The same Rust style check, which takes three of our own crates from here, so every pipeline when no saved checker fits. The publish stage of eprfs and epr, after their tests passed. | The eprfs, doorway and storage builds, which use the source in the tree. | The saved checker, as above. The epr publish script names an unreachable index, publishes nothing and fails. | Read: `genesis/orchestrator/rust-style/Cargo.lock:267-297`, `.cargo/config.toml:31`, `elohim/elohim-storage/Dockerfile:392-393`, `scripts/ci/cargo-publish-epr.sh:43-54`, `scripts/ci/publish_eprfs.py:567-581` |
| static.rust-lang.org | The orchestrator's Rust style check, so every pipeline: it adds `rustfmt` and `clippy` before it looks for a saved checker. Edge doorway and storage images when they are built again. Probably the eprfs and epr toolchain (inferred). | Local gates, once the pinned toolchain is installed. | None in the orchestrator. | Read: `genesis/orchestrator/rust-style-ci.sh:129-130`, `doorway/doorway-service/Dockerfile:34`, `elohim/epr/flake.nix:36`, `.husky/pre-push.bash:368` |
| Debian and Alpine packages (apt, apk) | The orchestrator's Rust style check, so every pipeline: its image has no Node and installs it with apt each time. Edge doorway and storage images when they are built again. | DNA, eprfs, epr, Storybook and Sophia, if already started. Genesis, unless its image lacks `jq`. Not known for App and the Edge validation: their page check asks apt for the browser's system packages, which the CI image may already hold. | None in the orchestrator. | Read: `genesis/orchestrator/rust-style-ci.sh:124-128`, `doorway/doorway-service/Dockerfile:24-31`, `elohim/elohim-storage/Dockerfile:59`, `genesis/Jenkinsfile:1710-1714`, `scripts/ci/verify-served-shell.sh:24-31` |
| npmjs | App and Genesis at checkout, where corepack downloads pnpm. The installs of App (its fonts are among the packages), Genesis seeding, Storybook, Sophia, Steward and the epr TypeScript tests. Every normal Edge run, because it builds the old installer image. The Edge deploy, which runs an install first, so even finished images cannot be deployed. The Edge validation, whose page check runs an install. | DNA and eprfs. Local gates in a prepared worktree; the seeder gate runs an install, which should need npmjs only when the worktree is out of date (not tried). | None. The second `pnpm install` in Genesis uses the same registry. | Observed: App #1591, `ci-checkout-corepack-live-pnpm-download-spof.md:25-27`. Read: `Jenkinsfile:1325-1326`, `genesis/Jenkinsfile:1490-1491`, `steward/device/Jenkinsfile:470`, `elohim/holochain/edgenode/scripts/Dockerfile:16`, `elohim/holochain/Jenkinsfile:1237-1239`, `scripts/ci/verify-served-shell.sh:29`, `scripts/ci/build-doorway-app-image.sh:11`, `genesis/orchestrator/gate-typescript.mjs:359-361` |
| Nexus npm | App on dev and main: the check for our published storage client asks three times, then says that Nexus is unreachable, publishes nothing and fails the build. The Sophia plugin step of the App build. The Sophia publish, which fails in the same way. | Installs of public packages, since 2026-07-30. | None. | Read: `Jenkinsfile:1509-1531`, `scripts/ci/registry-has.sh`, `Jenkinsfile:105`, `sophia.Jenkinsfile:378-395`, `.npmrc:20-21` |
| Nexus github-releases-proxy | Nothing that decides a build. | One Edge measurement prints that it was skipped and passes. | The skip. | Read: `scripts/ci/run-mesh-quiesce-stage.sh:59-65`, `scripts/ci/run-mesh-quiesce-stage.sh:106-115` |
| Jenkins artifacts | If Jenkins cannot save files: every orchestrator run, by hand too, because it saves two files of its own before it starts any pipeline. App, Edge, DNA and Sophia also save files and would fail there. If only the old files are lost: every automatic run on dev and main, because the orchestrator looks for the commit it last built in its ten newest finished builds and stops when none has it. | If Jenkins cannot save files: nothing that the orchestrator starts. If only the old files are lost: a run started by hand with `FORCE_COMMIT`, and a change request whose base can be computed. A lost style checker or build state costs only a rebuild. | For lost files, `FORCE_COMMIT`, naming the last commit known to be built. For failed saves, none. The Steward pipeline has a local UI build for a missing App artifact, but it names the submodule `app/sophia`, which does not exist, so it would fail. | Read; that a failed save stops the run is how Jenkins normally behaves. `genesis/orchestrator/Jenkinsfile:291`, `genesis/orchestrator/Jenkinsfile:3323`, `genesis/orchestrator/Jenkinsfile:3346`, `genesis/orchestrator/Jenkinsfile:709-788`, `genesis/orchestrator/Jenkinsfile:1729-1730`, `genesis/orchestrator/Jenkinsfile:2864-2869`, `genesis/orchestrator/Jenkinsfile:2468-2486`, `Jenkinsfile:1398`, `elohim/holochain/Jenkinsfile:111`, `elohim/holochain/dna/Jenkinsfile:515`, `sophia.Jenkinsfile:414-416`, `steward/device/Jenkinsfile:366-372`, `.gitmodules:2` |
| Nix caches | Probably DNA, eprfs, epr and Steward: each test pod of the DNA pipeline fetches 505 store paths again. | App, Genesis, Storybook, Sophia, Edge. | Nix could build from source. Whether that ends within the time limit is not known. | Read, outcome inferred: `elohim/holochain/dna/Jenkinsfile:118-121`, `elohim/holochain/dna/Jenkinsfile:332-336`, `steward/device/flake.nix:13-16` |
| Garage, the store behind the Rust compile cache | Nothing now. DNA #1403 failed on it. | DNA, with a slower compile. | Compile without `sccache`, the program that uses this cache. Recorded as working on DNA #1405; a full outage was not tried. | Observed: `sccache-garage-harden.md:67-83`. Read: `elohim/holochain/dna/elohim/flake.nix:69-75` |
| Font hosts (fonts.gstatic.com, fonts.googleapis.com, cdnjs.cloudflare.com) | Nothing on the branch: the App build copies its fonts from npm packages pinned in `pnpm-lock.yaml`. Before, the App build failed when one of these hosts did. | Every pipeline. | Not needed. | Observed, before the change: App #1717, recorded in the old script (`app/elohim-app/scripts/fetch-fonts.sh:15-20` at `5663544ea`). Read: `Jenkinsfile:1654`, `app/elohim-app/scripts/fetch-fonts.sh`, `app/elohim-app/.gitignore:54` |
| Playwright browser download | Only where the image that runs the check lacks the matching browser. App on dev and main ends red at its page check: its bundles are published, its site image is not built or deployed. Storybook ends red at its story test, before its image is built or deployed. The Edge validation ends red; after an orchestrated deploy it is a separate run, so the deploy stands. Browser scenarios in the Genesis API suite fail. | The Edge deploy. The other Genesis scenarios. Pipelines that open no browser. | A matching browser already in the image. Genesis and Storybook use the `ci-playwright` image for this; the App and Edge page checks run in the ordinary build images. Not known: whether any of them holds the matching version. | Read: `scripts/ci/verify-served-shell.sh:18-31`, `Jenkinsfile:946-985`, `elohim/holochain/Jenkinsfile:750-762`, `elohim/holochain/Jenkinsfile:379-388`, `scripts/ci/run-dataplane-validation.sh:126-132`, `app/elohim-library/Jenkinsfile:266-291`, `app/elohim-library/scripts/test-storybook-ci.sh:26`, `app/elohim-library/scripts/test-storybook-ci.sh:60-63`, `genesis/scripts/ci/e2e-verify-api.sh:98-102`, `genesis/Jenkinsfile:2278-2283` |
| SonarQube server | The App build on main, before it delivers anything. The Sophia build on dev and main, before it publishes: its scanner call has no fallback. | The App build on dev, marked unstable. Pipelines other than App and Sophia. | The unstable path, in App only and not on main. | Read: `Jenkinsfile:68`, `Jenkinsfile:1749-1775`, `sophia.Jenkinsfile:266-305` |
| get.pnpm.io and GitHub raw files | Creating a new development workspace, or its pnpm setup. | Existing workspaces and all pipelines. | None. | Read: `devfile.yaml:33-35`, `devfile.base.yaml:301-305` |
| PyPI, nodejs.org | No build, as far as a text search shows. Node comes from the images and from apt. | Every pipeline. | Not needed. | Read: no build file names them. Some helper scripts ask a person to run `pip install`, for example `app/elohim-app/scripts/conductor-store-sniff.py:21` |

Not covered: what is inside the CI images, which images the cluster nodes hold, any registry mirror
set up on the nodes, the Jenkins agent image and where it comes from, the submodules (including the
job that builds the conductor image), and downloads made by our own Node, Python or Rust programs or
by tools such as `wasm-pack`.

### Cheapest cures that need no Rust

In order of cost. The first four are ordinary changes in this repository. Most remove or soften
one dependency; only 8 and 10 help while Harbor is down. Cures 2 and 4 are done on branch
`nexus-and-fonts`, checked on a laptop only: the branch has not landed and no pipeline has run it.

1. **Clone less in the App pipeline.** Set a shallow clone at `Jenkinsfile:1308`, as the
   orchestrator, Edge and DNA do (200 commits). The two history reads found in that file need only the
   last commit (`Jenkinsfile:762`, `Jenkinsfile:1667`). The cost: SonarQube scans the same checkout
   and normally uses history to tell new code from old, and its verdict can stop main
   (`Jenkinsfile:1749-1775`). So shorten the clone on dev first and keep full history on main.
   Done when: a dev App build shows `--depth` in its fetch and finishes Checkout in under a minute,
   and its SonarQube result counts the same new code as before.
2. **Say "unreachable" when Nexus is unreachable.** *Done on branch `nexus-and-fonts`, not landed.*
   The storage client, `sophia-element` and epr crate checks now ask through
   `scripts/ci/registry-has.sh`, which tells "not published" from "could not ask", and they publish
   only on "not published". Nexus being down still stops these steps; it now says so.
   Done when: with the registry address pointed at a closed port, each check names the registry as
   unreachable and does not try to publish. `scripts/ci/registry-has.test.mjs` checks this for all three.
   Left to do, in other repositories: `sophia/Jenkinsfile`, of which `sophia.Jenkinsfile` is a copy,
   and `elohim/rakia/scripts/ci/cargo-publish-rakia.sh` still read any error as "not published".
3. **Lock the Nix inputs of epr and eprfs.** Commit a `flake.lock` for `elohim/epr/flake.nix`, which
   says itself that this is missing (lines 12-14). It needs a machine with Nix. GitHub is still
   needed for the first download.
   Done when: two runs on different days use the same input revisions, and neither resolves a branch.
4. **Stop downloading fonts during the App build.** *Done on branch `nexus-and-fonts`, not landed.*
   `app/elohim-app/scripts/fetch-fonts.sh` copies the fonts from four npm packages in the lockfile and
   uses no network. The App build needed npmjs already, so this adds no supplier.
   Done when: the App build passes with the three font hosts blocked. An alpha build passed on a laptop
   with all network off, but without the Sophia bundle and the cache WASM, which that laptop lacks. A
   Jenkins build is still to be seen.
5. **Stop building the two old images on every Edge run.** Today a Docker Hub or ghcr.io outage stops
   an Edge run even when its main images are reused. First move the mesh measurement, and the hApp
   download it needs, out of the Edge node image stage: turning that stage off would silently end the
   measurement on every commit (`elohim/holochain/Jenkinsfile:3233`,
   `scripts/ci/run-mesh-quiesce-stage.sh:286-291`). The deploy does not depend on the old images: each
   of the four main images marks the run as having something to deploy, whether pushed or reused
   (`elohim/holochain/Jenkinsfile:517-525`). No deploy stage found in this tree uses either image; three
   manifests in `genesis/orchestrator/manifests/edgenode/` still name both, and nothing found here
   applies them. *Steward's decision*: whether anything outside this repository uses the images.
   Done when: with Docker Hub and ghcr.io blocked, on a node that already holds the
   `moby/buildkit:v0.12.5` image of the Edge pod, an Edge run whose main images are reused reaches its
   deploy, and its log still shows the mesh measurement or its skip line.
6. **Fix the version of `alpine/socat`.** It is `:latest` in five manifests, for example
   `genesis/orchestrator/manifests/humans/_edgenode-conductor.template.yaml:452`. *Steward's
   decision*, because the change restarts conductor pods.
   Done when: a conductor pod restarts on a warm node while Docker Hub is blocked.
7. **Put the tools in the CI images.** pnpm and `oras` in the build images; Node, `rustfmt` and
   `clippy` in an image for the Rust style check, kept in Harbor, which that pod needs already. This
   takes apt and static.rust-lang.org out of the orchestrator's path, and Docker Hub too unless the
   Jenkins agent image comes from there (not known). *Steward's decision*: the images live in the
   `che-devworkspaces` repository and serve every pipeline.
   Done when: on a node that has never run the orchestrator, it reaches Determine Build Plan with
   those three blocked, and App passes Checkout with npmjs blocked.
8. **Name the CI images by digest and allow the copy on the node** (`IfNotPresent`). Apart from
   step 10, this is the only one that lets a build start while Harbor is down, and only on a warm
   node. *Steward's decision*: the choice of 2026-06-07, fresh images over surviving an outage,
   still stands. It names digests as the approved way if that changes
   (`.claude/memory/feedback_ci_pull_policy_always_freshness.md:18-22`).
   Done when: with Harbor blocked, the orchestrator pod starts on a node that ran it before.
9. **Keep the Docker Hub base images in Harbor.** *Cluster operator's decision*. It removes
   the need for Docker Hub but makes Harbor matter more, so it should come after 8 or 10.
   Done when: a cold Edge image build passes with Docker Hub blocked.
10. **Give Harbor a second source and an early warning.** *Cluster operator's decision*; these are
   items 1 and 2 of "Shape of the fix".
   Done when: the acceptance below is met.
11. **Keep the npm packages we install.** `scripts/ci/registry-npm-mirror.mjs` serves every tarball
   that `pnpm-lock.yaml` pins from the device's own store, then from another device's mirror, and only
   then from npmjs. No build uses it yet. Tried on one laptop on 2026-12-30 with npmjs unreachable:
   `pnpm fetch` into an empty store restored the 2,455 packages this platform needs in 20 s from the
   store, and in 18 s through a second mirror on the same laptop whose only source was the first.
   Without the mirror the same command failed. The store holds 1.3 GB for all platforms.
   It serves only what the lockfile pins, so packages are added and updated without it.
   Still open, in order:
   - *pnpm itself.* Corepack downloads it before any install, and that is the one npmjs failure we have
     recorded (App #1591). Pin its hash in `packageManager`, as Sophia does, and serve it too; or do
     step 7.
   - *Two devices.* The mirror listens on the device itself only. How a second device reaches it is
     not settled; a tunnel is enough for a trial.
   - *A build that uses it.* Done when: an App build with an empty store passes its install with
     npmjs blocked.
   - *Cargo.* The same shape fits: `Cargo.lock` pins a sha256 for each crate, and cargo keeps the
     original files, so a device can start from what it has. Cargo also reads an index, which this
     does not serve.

   What it is, by the P2P design gate: a stored tarball is **Ephemeral (C)**, rebuilt from npmjs or a
   peer, with no DHT entry, no head and no table. Its address is the lockfile's sha512, the one hash
   the repository already declares. It is a cache on one person's devices, so it earns no credit,
   promises no copy, and is not a commons pool; offering it to others needs a grant and a look at each
   licence. Worst holder: someone who can reach a mirror can ask which packages it holds, and a peer
   that is asked learns which ones we install. It is input to station
   `blob-durability/Package-recovery`, not its completion: that needs a clean worker, scoped grants
   and each registry switched off in turn. It is not in the signed store, because `epr artifact put`
   takes only our own built programs and its record would say that we computed the file; an honest
   "fetched and checked" record needs Rust. One event for each package would also fill about 9% of a
   device's channel list.

## Acceptance

A single Harbor instance going unhealthy no longer halts all CI; degradation is observable
ahead of an ImagePullBackOff cascade.

This is about Harbor only, the subject of this item. Meeting it would leave the other suppliers in the
2026-12-30 table able to stop CI by themselves; cures 1 to 7 are about those and do not count toward it.
