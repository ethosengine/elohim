# C3 evidence: the carry watcher held by the device supervisor

Captured on the carrier device (did:key:z6MkpZRh…VMZB) between 2026-12-05T23:38Z and
2026-12-06T01:50Z. Tool and home paths are replaced by `<tools>`, `<home>` and `<scratch>`.

| Claim | Files |
|---|---|
| Declared with the ready line, under grant G (`bafyreiel4kyl…`) | `0-declaration-command.txt`, `1-declaration.txt` |
| The supervisor loads it and holds it ready, with no identity-rung kill | `2-reload.txt`, `3-status-after-reload.txt`, `4-status-45s.txt`, `5-ready-line.txt` |
| One SIGTERM at 23:39:20Z, and the supervisor restarts it ready in under 20 s | `6-term-at.txt`, `7-status-after-term.txt`, `8-ark-rows-after-term.txt`, `9-watcher-lines-across-restart.txt` |
| After the restart, a pass answers a proposal: acknowledged, then declined before launch (governance) | `10-proposal-ack-decline.txt` |
| Each later proposal checked against G before its acknowledgement | `11-proposal-A-show.json`, `12-proposal-A2-show.json`, `13-proposal-A3-show.json` |
| Two yields, then the launch of the carried eprfs gate for `a930d891ab` at 01:47:58Z | `14-watcher-lines-yield-then-launch.txt`, `15-launch-parent-chain.txt` |

The verdict of that run (1141 s) was reused by the dev push that landed `a930d891ab`, which printed
`admit exec-root`; that output is on the pushing device.
