---
id: on-demand-source-1d-local-core-brief
gap: plans__2026-12-06-on-demand-source-and-shared-builds-plan#2
actor: agent:implementer@gpt-6.2-astra
serves: [materialize-what-is-read]
base: f8cfec168120cd8916c8ee169a842b1c2a98eac7
---

# Read a verified source tree through its local descriptor

Implement the library portion of station 1D in eprfs-core. Build parallel canonical metadata from a verified v1 tree. Bind the repository and producer's revision and tree identifiers in an opaque source identity. Look up, list, stat and read by walking from a pinned descriptor on a local store. Use independent store observations to compare metadata-only operations and whole-leaf reads with an eager fixture, including a symlink. Distinguish corrupt objects, inconsistent lengths and missing leaves.

Stop after the library tests, eprfs gate and fleet-roll preflight. Publish a self ref and give the integrator its head and gate evidence. The full 1D commitment stays open for a mounted build, two devices and editable workspaces. Brit owns its producer and worktree integration. A live source-read grant requires separate authority.
