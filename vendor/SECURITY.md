# Security patches for pinned dependencies

These directories carry local changes to crates.io sources. The table lists
SHA-256 checksums of the original .crate archives. Compare the source trees
and normalized Cargo.toml files with those archives when refreshing a patch.
The repository supplies the Apache 2.0 license text for the Holochain and
Kitsune crates. Upstream packaging metadata, nested locks and the Sharks
benchmark harness are omitted. Upstream lint attributes remain with the
imported sources. Kitsune bootstrap sources also follow the repository’s pinned Rust 2024 formatter.

| Crate | Original SHA-256 |
| --- | --- |
| holochain_metrics 0.7.0 | 3c9ccd18731360c948a3d6b1de9f97b78f3000cf79bb24056fd738f16e139c0f |
| holochain_p2p 0.7.0 | 016f811a535eefe632f6cb797539445b31e647ac6bbcf18a8c6b04b2a3f40753 |
| kitsune2_bootstrap_srv 0.5.1 | 8d87ece6c9e394a355fd4170fa2935087c4eaf71ce7e3b7aa26b06d16d6b3ac9 |
| iroh-gossip 0.103.0 | 74c4170847b5603f489c4d7771f1e7b263fa63a2521dbbb747601931987aa777 |
| sharks 0.5.0 | 902b1e955f8a2e429fb1bad49f83fb952e6195d3c360ac547ff00fb826388753 |
| swapvec 0.3.0 | ec5f895272298fe2ed7c8f15dcee10b00ce396c8caebd602275fd10f49797d02 |

## Sweettest

The local patches apply only to the standalone native test workspace.

- **ZIP (#1044, #1058–1061)**. The metrics crate's Windows downloader allows
  ZIP 9.5 or newer on the 9.x line. The libsodium build dependency also
  needs a compatible release. Check that only ZIP 9.9.0 or a later patched
  version resolves when either parent changes.
- **Quinn (#785)**. Change only the protocol constraint in holochain_p2p.
  Keep Quinn 0.11.9 and socket2 0.6.3 pinned. Upstream pinned these three
  packages together after Windows connection failures with quinn-proto
  0.11.15. Verify the Windows zero-arc tests before extending this change
  to another runtime. Remove the patch when Holochain accepts the fixed
  protocol library directly.
- **Kitsune relay and iroh 1.7**. Sweettest's in-process rendezvous signs
  against the loopback URL advertised by the listener. Protocol v3 requires
  that binding. Listeners without a configured URL only negotiate v1 or v2.
  The relay client appends its own path. Run the embedded relay tests and
  the two-agent doorway test when updating this patch. Remove it when the
  upstream server supports URL-bound negotiation in Sweettest.
- **OpenTelemetry (#832)**. The embedded Kitsune library needs no standalone
  OTLP exporter. Its binary and exporter module require the optional otlp
  feature. Holochain uses SDK 0.31 for metrics alone. The affected propagation
  module requires trace. Check that `cargo tree --locked -e features -i
  opentelemetry_sdk` shows only metrics. Revisit before enabling trace or
  otlp. Remove these changes when the parents accept SDK 0.32.1 or newer.

## Storage, steward and EPRFS

- **Sharks (#514, #740)**. The dealer samples every nonconstant coefficient
  over all 256 bytes, including zero. The share encoding and interpolation
  stay unchanged. Existing shares retain their original distribution.
  Run the zero-coefficient test in the vendored crate when replacing it
  with an upstream fix. Storage uses the path directly so steward inherits it.
- **LZ4 Flex (#524)**. Swapvec uses the same patched 0.11.7 line as storage.
  Retire the patch when Cozo resolves a swapvec release using a fixed codec.
- **iroh-gossip**. Storage uses the upstream 0.103.0 source with the Serde
  minimum lowered from 1.0.229 to 1.0.228 to match Holochain's exact pin.
  Remove the patch when both crates accept the same Serde release.
  EPRFS uses the published crate directly.
- **DNS (#537–538, #924–925, #991–994)**. Storage and steward resolve
  Hickory 0.26.4 via libp2p 0.57.1. EPRFS no longer resolves Hickory.
  The iroh 1.7 migration also retires the iroh-quinn-proto patch.
