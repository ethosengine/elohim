---
epr-stations-version: 1
habit: runtime-upgrade-propagation
version: 6
---

- **F5** — one release plane for tools: brit, epr, rakia and ark publish as release-manifest channel heads named by derivation, and a changelog is a projection over fulfilled commitments

  After: F5-epr-trial, F5-ark

  Verify: a changelog reproduced from fulfilled commitments, and a release whose test status and
  publish status are reported separately.

- **Previous-on-death** — a peer release runs beside the installed one first: the installed head moves only after the new peer has served and exchanged for its trial time, and any death in that time brings the previous peer back

  Verify: a trial of a good release and of a release that dies, each run on a device, with the previous peer serving again after the second; a failed start of either never ends ark

- **F5-epr-trial** — the peer daemon itself finds a newer epr release, asks ark to try it and installs it when it passes, with no person or session starting the update; an update started at session start still installs without a trial

  After: Previous-on-death

  Verify: one attended good trial and one attended bad trial on a device, then one unattended update, each with its record and the note a person reads

- **F5-ark** — a device follows an ark release by itself: a new ark takes over on a quiet device, and the ark before it comes back when the new one fails

  After: F5-epr-trial

  Verify: an ark update started by the peer daemon on a device, and one failed ark that gave way to the one before it, each with its receipt

- **Session-start-by-trial** — an update at session start asks ark for a trial when ark can try one; it does not hold F5 open

  After: F5-epr-trial

  Verify: a session start on a device with a newer release takes the trial road, and the same start with no trial-able ark updates as before
