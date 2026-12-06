---
id: on-demand-source-1d-local-core-report
gap: plans__2026-12-06-on-demand-source-and-shared-builds-plan#2
actor: agent:implementer@gpt-6.2-astra
status: HOLD
base: f8cfec168120cd8916c8ee169a842b1c2a98eac7
commits: [89e2dfd95c, 85a0bb272c, a836fd2886, f6389ec224, 2edae97aa4]
serves: [materialize-what-is-read]
---

# Local source-resolution proof for station 1D

The [brief](task-source-core-brief.md) ends at the local library gate. That slice passed on Shem at `2edae97aa448a48952d1f627a891b9a592ec885d`. The full station remains open for an enrolled second worker, a mount and isolated edits. [Remaining integration probes](source-review-addendum.md)

`eprfs_core::source::seal_source` writes parallel metadata from a verified v1 tree and writes the descriptor last. Its opaque source identity binds a producer-defined kind and reference. The test producer encodes its repository, commit and tree in those reference bytes. Each metadata directory binds a v1 directory CID to size rows in raw-name order and links to child metadata. Resealing the fixture produced the same descriptor, and the original v1 directory retained its bytes and CID.

`Hydrator::open` pins the descriptor. Lookup, lstat, listing and whole-leaf reads walk from it using local-only storage and verify each object against its parent. A symlink read returns the literal target bytes. The test resolves its fixture’s relative target under the same descriptor. Directory and leaf caches belong to that hydrator instance. The builder and reader use an existing local v1 closure. Retention during garbage collection remains a producer obligation.

## Measurements

An independent counting storage adapter observed exactly five records and zero bodies while listing and checking the sizes of 2,500 unrelated files. Every size matched the eager tree. Opening the source, include symlink and referenced header produced exactly those three leaf fetches. Reopening the header produced no further fetch. The fixture also checked a non-UTF-8 directory name.

Fault injection distinguished metadata bytes failing their CID check, a verified body's mismatch with its declared length and a missing body. Three additional regressions cover a raw CID presented as a child metadata link, root file access at zero directory depth, and building an eight-directory chain with a single pending slot. The raw-CID case observed zero reads of the named body. Independent technical review approved the local slice after these corrections.

## Gate evidence

| Command | Exit | Elapsed |
|---|---|---|
| `cargo test --locked --manifest-path elohim/eprfs/Cargo.toml -p eprfs-core --lib source::tests` | `EXIT=0` (five tests) | 8 s |
| `TMPDIR=/var/tmp/shem-on-demand-1d just gate eprfs` | `EXIT=0` | 1,443 s |
| `just gate rust-style` | `EXIT=0` | 42 s |

The final workspace gate included the five fixture tests and the core purity scan. An earlier run had omitted the new module from that scan. The passing run recorded the EPRFS gate evidence at the code revision above. The native path context lists both `eprfs` and `eprfs-live-corpus`. The local gate named in this brief was `eprfs`.

The registry precheck required `eprfs-core` 0.3.9, `eprfs-storage` 0.3.13, `eprfs-meta` 0.3.10 and `eprfs-local` 0.3.11. Eight workspace locks moved under `bridges/{cargo,jenkins,k8s}`, `crates/elohim-blob-store`, `elohim`, `elohim/elohim-storage`, `elohim/eprfs` and `steward/node`. Rehearsing the range against dev selected an Edge build and deployment. The integrator holds the self ref for a steward-authorized roll. One scoped review-fix commit used Git after Brit refused the independent worktree during the integrator’s pending rebase.

This proof covers local library reads. Mount behavior, second-device transfer, source-read authorization and editable workspaces remain unverified. The station checkbox stays open.
