# hREA DNA — workdir

This directory holds the **external** hREA DNA bundle. hREA is published
by the Holochain hREA team (Lynn Foster, Bob Haugen, et al.); we consume
it as a versioned binary, not by building it ourselves.

## Wave 3 design context

Wave 3 of the cross-wave guidance adds hREA as a projection target for
VF-shaped writes. The valueflows bridge (at `bridges/valueflows/`)
translates VF-GraphQL queries and mutations and projects them into hREA
entries via per-Human cells provisioned during the VFBinding handshake.

See:
- `genesis/docs/content/elohim-protocol/architecture/2026-05-20-wave3-valueflows-hrea-interop-design.md`
- `https://github.com/h-REA/hREA/releases`

## Fetching the bundle

The `hrea.dna` binary is **not in git** (it's a built artifact from
upstream releases). To populate this directory:

```bash
# From the repository root, read the pin above the hrea role.
(
set -e
VERSION=$(grep "^  # version_pin:" elohim/holochain/dna/elohim/workdir/happ.yaml \
            | awk '{print $3}' | tr -d '"')
if [ -z "$VERSION" ] || [ "$VERSION" = "0.0.0" ]; then
    echo "ERROR: no real version pinned in happ.yaml yet (still 0.0.0 placeholder)"
    exit 1
fi
mkdir -p elohim/holochain/dna/hrea/workdir
curl -fL -o elohim/holochain/dna/hrea/workdir/hrea.dna \
    "https://github.com/h-REA/hREA/releases/download/${VERSION}/hrea.dna"
curl -fL -o elohim/holochain/dna/hrea/workdir/hrea.dna.sha256 \
    "https://github.com/h-REA/hREA/releases/download/${VERSION}/hrea.dna.sha256"
cd elohim/holochain/dna/hrea/workdir
sha256sum --check hrea.dna.sha256
)
```

Use the bundle only if the command succeeds and prints `hrea.dna: OK`.
If upstream omits the checksum and returns HTTP 404, `curl -fL` stops the
subshell. A failed download or check can leave files in the workdir.
Silently accepting an unverified binary is not acceptable.

If the upstream URL changes, update both this README and the happ.yaml
`version_pin` comment.

## Currently pinned version

See the `version_pin` comment in `elohim/holochain/dna/elohim/workdir/happ.yaml`.
The placeholder `0.0.0` means no release has been selected. The role is commented out.
