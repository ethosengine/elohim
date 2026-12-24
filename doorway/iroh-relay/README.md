# iroh-relay — packaging for our own peer-connectivity relay server

**Scope:** what this directory is and how to bump the pinned relay version.
For how the Elohim Protocol deploys and operates the relay, see the design
doc linked at the bottom.

This directory holds no Rust source. Its `Dockerfile` uses `cargo install`
to build the published `iroh-relay` crate from crates.io and package it as a
container image. The crate is the relay component of the third-party `iroh`
p2p networking stack. Keep it "stock" (no local patches, no fork). Code
review is the only check on that rule. If a behavior change needs more
than a version bump, contribute it upstream to `iroh-relay`.

The relay helps two peers reach each other when they can't connect directly
because of a NAT or firewall. It forwards their traffic without joining the
conversation or reading it. The traffic stays end-to-end encrypted.

We run our own relay at each premise (a self-hosted deployment site) so
peer connectivity stays under the project's control. Each premise deploys
a relay pod alongside "doorway", the project's gateway service (see
`doorway/`). The design doc explains how doorway is wired to its relay.

**A version bump is fleet-wide, not per-premise:** both premise manifests
pull the same versioned Harbor tag. Publishing a new version creates a
different tag. Both manifests need the new tag for both premises to pick
it up on their next deploy.

## Building it

**Local smoke test** — confirms the pinned version still compiles.
From the repository root, run the following command.

```sh
docker build -t iroh-relay-test doorway/iroh-relay
```

Docker reads the Dockerfile's own `ARG IROH_RELAY_VERSION=…` default,
so there is nothing to fill in.

You need a local Docker daemon (or a compatible OCI builder) and network
access to crates.io. No special credentials are needed. Expect several
minutes for a build from source. A `docker build` exit code of `0` means the
build passed. If the version doesn't exist on crates.io, `cargo install`
should fail early with a "not found"/no matching package error.

To test a *different* version, pass `--build-arg IROH_RELAY_VERSION=0.96.0`
for example, keeping `doorway/iroh-relay` as the build context. If you lack
the local prerequisites, check the relay build in CI with someone who
has Jenkins access. A feature branch alone won't run that build.

**CI build/push** ships the image. The "elohim-edge" pipeline
(`elohim/holochain/Jenkinsfile`) tracks `doorway/iroh-relay/**`. Its scripts
use `nerdctl` and `buildkitd` sockets on the Jenkins build agent.
Pull requests and branches other than `dev` and `main` run in gate-only
mode and skip the relay build and publication.

- In a full build, `scripts/ci/build-iroh-relay.sh` supplies the version
  explicitly. A build can expose a nonexistent or non-compiling version.
  It doesn't test the wire protocol.
- At publication, `scripts/ci/push-iroh-relay.sh` attempts to push
  `harbor.ethosengine.com/ethosengine/iroh-relay:<version>-<commit-hash>`
  to Harbor, our container registry.
- **Landing on `dev`** also requests the `:<version>-dev-latest` alias in
  that pipeline. No further push is needed. The manifests pull this alias.
  For example, the old release used `0.95.1-dev-latest`.

Check the relay push output for the expected tag. A failed relay build
can leave the overall pipeline green, and the push script exits successfully
even when it reports a failure. Without Harbor/Jenkins access, you can
verify the local build and the `dev` landing. Ask someone with access to
confirm publication separately.

## Bumping the pinned version

Any contributor can propose an upstream release for a security fix or a
bugfix. There's no schedule. The **conductor** is the Holochain node
runtime in the `elohim/holochain-conductor` submodule. It has its own
release cadence. Its embedded iroh client and the relay must speak the
same wire protocol.

**Current pairing** (update this line at step 4, every bump): relay
`1.0.3` ↔ conductor `0.7.0` with the stock `iroh-relay` client `1.0.3`.

1. **Find the conductor's pinned client version.** Read
   `elohim/holochain-conductor/Cargo.lock`. Follow `holochain` through
   `holochain_p2p`, `kitsune2` and `kitsune2_transport_iroh` to `iroh`
   and `iroh-relay`. Record the client version separately from the
   Holochain release number.
2. **Check compatibility before changing the pin.** Compare the candidate
   server with that client, even for a patch release. Repeat the check
   whenever the conductor submodule changes. Section 2.4 of the design
   doc describes how `1.0.3` negotiates V1 and V2. The historical
   two-constant test below cannot establish compatibility for this pair.
   If you can't establish a compatible protocol, stop and consult the
   version contract in the design doc.
3. **Coordinate the change.** The version contract in
   `genesis/orchestrator/manifests/doorway/alpha.yaml` calls for the
   relay tag and the conductor submodule pin to move in the same push.
   Check the `IROH_RELAY_VERSION` defaults in `doorway/iroh-relay/Dockerfile`
   and both CI scripts above. Keep all three in sync with the new
   version and the image tags in `alpha.yaml` and `alpha-b.yaml` in that
   manifest directory.
4. **Build and record the pairing.** Run the local smoke test above when
   available. Update "Current pairing" with the server, conductor and client
   versions, then commit. Land on `dev`, the integration branch, via a
   local fast-forward merge. Hand the bump to someone who can land it if
   you can't. Check publication as described above.
5. **If a mismatch reaches `dev-latest` anyway**, restore the previous
   compatible pairing and land the revert on `dev` the same way. For
   faster recovery, an operator can point the affected premise's manifest
   under `genesis/orchestrator/manifests/doorway/` at the known compatible
   `:<version>-<that-commit-hash>` image instead of `:<version>-dev-latest`.
   Verify the exact published tag. The normal build uses a full hash.

A protocol mismatch may first appear as peers failing to connect through
the relay. The reachability probe checks a V1 handshake. It cannot tell
you whether the chosen conductor and relay work together. Checking live
peer connectivity after deployment is outside this guide's scope.

**Historical examples only. Do not use these commands for the current pairing.**

The former pairing was relay `0.95.1` ↔ conductor `0.6.3`. Its dependency
chain was `holochain → kitsune2 →
   kitsune2_transport_iroh → iroh-holochain → iroh-relay-holochain`.
The republished client and `iroh-holochain` both happened to be `0.95.1`.
The old check required **constant equality, not version-number equality**.

That check required a local Rust toolchain and an initialized submodule
(`git submodule update
--init elohim/holochain-conductor`). A contributor
without either had to hand off the check. Docker's throwaway build never
populated the host's cargo cache. These were the two host commands.

- `cargo install iroh-relay
   --version <candidate> --locked --features server --root
   /tmp/iroh-relay-check`
- `cargo install iroh-relay-holochain --version
   <version from step 1> --locked --features server --root
   /tmp/iroh-relay-holochain-check`

Each compile took several minutes. Under `~/.cargo/registry/src/index.crates.io-*/`,
the comparison used `src/http.rs` in `iroh-relay-<candidate>/` and
`iroh-relay-holochain-<version>/`. Both had to match on `RELAY_PROTOCOL_VERSION =
"iroh-relay-v1"` and `RELAY_PATH = "/relay"`. A difference meant stopping
to consult the design doc. The old instructions changed only
`ARG IROH_RELAY_VERSION=x.y.z` in `iroh-relay/Dockerfile` and used
`git
   log -- iroh-relay/Dockerfile` to find a rollback commit.
That path and the single-file procedure are obsolete.

Full rationale (why running our own relay matters), the version contract and
compatibility evidence, and deployment details:
`genesis/docs/content/elohim-protocol/architecture/2026-08-05-wave2-relay-sovereignty-design.md`
(path from repo root).
