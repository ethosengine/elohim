---
id: "backlog-edge-build-waits-for-memory-beside-dna-and-eprfs"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "The Edge build pod cannot start while the DNA and eprfs builds run: it misses by 0.08 GB"
slug: "edge-build-waits-for-memory-beside-dna-and-eprfs"
written: "2026-12-23"
author: "gate lane, landing ef7b1fbd6"
status: "open"
priority: "medium"
jobs: [elohim-edge, elohim-holochain, elohim-eprfs]
tags: [ci, capacity, wall-clock]
---

Orchestrator #2762 dispatched DNA #1576, eprfs #374 and Edge #2018 together at 14:21Z on 2026-12-23. The Edge pod
stayed `Unschedulable`, was given up once ("Failed to launch") and created again. Edge #2015 had 43 such lines and one
failed launch, then succeeded; #2016 and #2017 had none.

Read from Prometheus at 14:44Z: the Edge pod requests 4.83 GB. Its cache volumes bind it to one node (`intel-nuc`; the
other nodes answer volume conflict, affinity or taint). That node had 4.75 GB unrequested, with the DNA and eprfs pods
holding 4.56 GB each. Other nodes had 13 to 101 GB free.

The build is late, not broken: it starts when either neighbour ends. The cost is wall-clock on every landing that
selects all three. Not measured: what the Edge pod uses against its request.

Ways out, cheapest first: lower one of the three requests by 0.1 GB, if its measured use allows; let the eprfs build,
which needs none of the Edge caches, run on another node; or have the orchestrator start Edge after eprfs.
