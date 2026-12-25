# Doorway deployment manifests

**None of the five Doorway configurations here is ready to enforce
delegated writes for Eclipse Che.** All five set `DEV_MODE` to `"true"`.
If you are reviewing a candidate, check the manifest and the storage
node it uses before enabling Che access.

| Manifest | What to check |
| --- | --- |
| `alpha.yaml`, `alpha-b.yaml` | Both observe authorization decisions. A denied decision in the log can still accompany a forwarded write. |
| `staging.yaml`, `prod.yaml` | Both enable development mode despite the warning in the alpha configuration. |
| `staging-read.yaml` | The read replicas also enable development mode. |

These files describe the intended deployments. Check separate deployment
evidence to establish what a running instance uses.

## Follow a Che write

The [keyless Che client](../../../docs/superpowers/specs/2026-06-26-che-keyless-governed-peer-client-design.md)
uses a portal JWT to identify the caller when it asks Doorway to distribute
shards. The workspace holds no signing key. Doorway needs to verify the
token and check that the caller still has permission to act.

For `POST /db/content` and `POST /db/content/bulk`, Doorway asks storage
to authorize the operation through `POST /api/v1/authorize-operation`.
In enforcement mode, a missing or revoked `delegates-compute` commitment
returns 403. If a legitimate write fails, check that the commitment covers
this caller and operation on the storage node behind this Doorway.

## Review the startup settings

In `doorway/doorway-service/src/config.rs`, `Args::validate()` checks the
following combination when `CHE_FACING` is enabled. An invalid combination
stops Doorway at startup.

| Doorway setting | Required value | Purpose |
| --- | --- | --- |
| `CHE_FACING` | `true` | Enable the startup checks. |
| `DELEGATES_COMPUTE_OP_GATE` | `enforce` | Require authorization for each covered request. |
| `DEV_MODE` | Unset or `false` | Disable development shortcuts required to be off at boot. |
| `JWT_SECRET` | A strong secret of at least 32 bytes | Verify the portal JWT. Rust checks the UTF-8 byte length. |

Check the declared network stage and configured secret separately.
Development mode alone cannot tell you whether Doorway verifies a JWT.
The effective secret must remain nonblank after trimming.

Check the two storage permissions separately. Doorway can start even if
the storage node has the wrong seed permissions.

- Leave `ALLOW_SEED_SHARD_MANIFEST` unset. Use the governed process to
  create shard manifests.
- Leave `ALLOW_SEED_DELEGATES_COMPUTE` unset in production. Only the
  designated test node should use `1` to seed the bounded Matthew-to-Che
  commitment.

The operator and architect choose the node. A dedicated deployment can
keep alpha's portal handoff fixtures running. Reusing alpha requires a
plan for those fixtures because they rely on development mode. Arrange
the bounded commitment on the chosen node before enabling enforcement.
A successful startup alone cannot show that a caller has that grant.

## Where Doorway fits

Doorway routes HTTP and WebSocket traffic, helps peers discover and
signal one another, and serves cached content through REST. It can also
hold keys for hosted users and register relationship-based recovery
agreements.

The gateway runs separately from the edge StatefulSet. ClusterIP services
connect it to conductors and storage. Increase hosted agent capacity through
the conductor pool. The staging read replicas serve a different need.
See the [scaling guide](../../../../doorway/doorway-service/SCALING.md)
for placement and capacity planning.
