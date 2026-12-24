# DNA Archive

This directory contains archived DNA builds for migration support.

Before packing the next version, check that `elohim/workdir/lamad.dna` still holds the
previous release. From `elohim/holochain/dna/`, set `PREVIOUS_VERSION` to that release’s
label (for example, `v1`). This Bash example refuses to overwrite an existing archive.

```bash
(
  set -eC
  archive="archive/lamad-${PREVIOUS_VERSION:?Set the previous release label}.dna"
  cat < elohim/workdir/lamad.dna > "$archive"
  cmp elohim/workdir/lamad.dna "$archive"
)
```

If the copy or comparison fails, check the source and archive before repacking.
A matching copy lets future versions bundle the old DNA for migration.
