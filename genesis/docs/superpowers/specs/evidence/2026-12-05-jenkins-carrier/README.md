---
id: jenkins-carrier-key-readings
status: Draft
class: process-meta
context-tier: disclosed
steward: human:matthew
graduation-trigger: Both edge supervisors provide comparable canonical gate material for both projects.
cites: []
---

# Can either edge runner reproduce the device gate key?

The device captured the adjacent canonical UTF-8 JSON files at dev `c0d0b51b81072456854a27310415c4583fd4de31`. Their SHA-256 sums are the gate keys. This is the output of gateKeyMaterial with the registry project, gateChildEnv, its decoded GATE_CARGO_ENV and the ordinary gate input class. The probe only reads inputs. The JSON has no trailing newline.

| Project | ThinkPad key | Edge node 1 | Edge node 2 |
|---|---|---|---|
| Gate-key computation today | Both canonical materials captured | Existing jobs report no gate key | Existing jobs report no gate key |
| eprfs | `2ad2ecd93cc04227b0a711520add23a196c47758329a5ea2a048b37702515c60` | unmeasured | unmeasured |
| orchestrator | `f93c777b56016758eb29bf45df3d59cff2226030f67d2c338d8d170cd9b2bd3b` | unmeasured | unmeasured |

Orchestrator #2573 selected an edge pod with ci-builder:latest and a separate rust:1.100.0-bookworm style container. The builder recipe at che-devworkspaces gitlink a14b9bb39b uses node:24-bookworm and installs no Rust compiler. The sidecar's compiler is unavailable to a process in the builder by default. eprfs #302 reported cargo 1.100.0 inside ci-builder-nix:latest with the epr flake. Its affinity permits operations or edge. Shem verified full fetch and empty RUSTFLAGS/RUSTC_WRAPPER on eprfs #302, and Node v24.23.0 in orchestrator #2573 versus the device’s v24.21.0. This suite field would already differ on that job. Neither log identifies a physical edge node together with a gate key. A pipeline result cannot fill either cell. [Orchestrator archive](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2573/artifact/actual-build-graph.json) · [eprfs console](https://jenkins.ethosengine.com/job/elohim-eprfs/job/dev/302/console)

| Material or prerequisite | Device at this commit | What each edge runner must reproduce |
|---|---|---|
| v, project, run, manifest | v3, registry name, typed recipe and manifest blob | Same bytes at candidate. Jenkins stages select different commands, including nextest with blob-store in eprfs. Execute the gate recipe to produce a reusable result. |
| steps | One brit step fingerprint for eprfs, none for orchestrator | Same selected step sources, input class and fingerprint implementation. |
| dirTree, reads | Filtered project tree plus 242 audited reads for eprfs, 108 for orchestrator | Same Git objects, glob results and read scope. |
| recipeFile, runner, compilerTools, cargoConfig | Recipe, shared runner, seven/three declared tool-source blobs respectively, root Cargo config | Use the same pinned checkout. These blobs do not attest installed executable bytes. |
| env | Both pin RUSTUP_TOOLCHAIN=1.100.0. eprfs also keys jobs=6, test threads=4 and three declared C/C++ build settings. | Resolve the device policy and manifest with gateChildEnv inside the execution environment. |
| rustc | SHA-256 of full rustc -vV stdout for both, be69adad… | A missing compiler yields null. A release number alone omits host, commit and LLVM. Compare stdout hash before execution. |
| native | eprfs alone keys the source closure CID from epr bin source-state, toolchain string and raw manifest CID | Use a compatible native evaluator against a clean candidate at the exact commit. The Rust evaluator hashes path and tree identities. A dirty or wrong head is a miss. |
| gitlinks, packages | Empty arrays in both materials | Recompute at candidate. A matching parent gitlink does not materialize an absent submodule needed for execution. |
| suite | Orchestrator alone keys the inventory, package digest and Node v24.21.0 | Compare the exact Node patch and both digests. node:24-bookworm and a moving image tag establish no patch equality. |
| Sysroot, tool pins, UID, depth | No separate sysroot path, UID or depth field. Some tools enter via suite, rustc, native or repository inputs. | Compare tool provenance and execution-root/bootstrap checks separately. A shallow clone can produce identical bytes if all required objects are present. Depth 200 in the orchestrator can omit a base required by a recipe. UID matters to what the recipe can execute. Record it independently. |

**Smallest change to test.** Run the existing key reader and gate in the same pinned environment. For the orchestrator builder provide the pinned compiler there and select the suite's Node patch. For eprfs first probe inside the already-declared flake. Provide the existing approved epr and brit tools to both. No global gate re-key is needed for this experiment. Archive each runner's material beside commit, actual node identity, image digest and tool versions. Compare each file byte-for-byte to its device counterpart. A differing field identifies the next change. Matching keys qualify the inputs only. Eligibility also requires the exact recipe, approved execution root and grant. No available reading establishes an image change sufficient for both nodes yet.

To repeat a reading, run the adjacent read-material.mjs by absolute path from the root of a clean checkout of the specified commit, inside the proposed gate environment. Pass the project and full SHA. Redirect stdout to a file outside the checkout and compare with cmp. Stderr reports the key or a refusal. The probe starts no gate, signs nothing and requests no grant.

**Settled dev reading.** After the runner batch landed, the checked-in probe ran again from a clean checkout of `518e533250b91ed8ab42e2736570b628c92d378a`. The new device keys are below. The runner readings for both projects on both edge nodes remain unmeasured.

- orchestrator: `4067fc9f63c3aba6040066f17c52481216ca4fd12b5b269768cde214c4fd7fa7`
- eprfs: `25b8a06c3767134a3ab2e1bbc378833f78230fa4de8f1a50990f68074d19d22a`
