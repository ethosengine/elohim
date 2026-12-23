---
id: "backlog-sign-up-fails-when-the-conductor-database-is-busy"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "A person's sign-up fails outright when the conductor's database is busy for a moment"
slug: "sign-up-fails-when-the-conductor-database-is-busy"
written: "2026-12-23"
author: "agent:claude-opus-5-6, while reading why genesis #1849 was UNSTABLE"
status: "backlog"
priority: "medium"
area: "doorway/provisioning"
domain: "imagodei"
jobs: [elohim-edge]
relatedNodeIds:
  - "backlog:storage-sqlite-locked-surfaces-as-500-despite-busy-timeout"
---

# Sign-up fails when the conductor's database is busy

| # | Problem | Evidence | State |
|---|---|---|---|
| 1 | The doorway installs a new person's app, asks the conductor to enable it, and treats "database is locked" as a refusal. The person is told that sign-up failed. | genesis #1849, 2026-12-23, `features/deployment/staging-validation.feature:28`: `Failed to enable app on conductor-1: … StateMutationError(Sqlx(Database(SqliteError { code: 517, message: "database is locked" })))`. The fleet had been rolled within the hour. One occurrence; the error text is absent from genesis #1844 to #1848. | open |

**What happens today.** `doorway/doorway-service/src/conductor/provisioner.rs` (step 5, "Enable app")
classes the answer as `Refused`, uninstalls what it had just installed and returns the error. From
reading the code, that path leaves nothing half-made. It does not try again.

**Why waiting longer inside the database does not help.** 517 is SQLite's `SQLITE_BUSY_SNAPSHOT`: a
transaction that began as a read tried to write after another writer had moved on. SQLite answers at
once, and `busy_timeout` does not apply. The transaction has to be started again.

**Two places to answer it, not a ruling:**

- In the conductor, start the transaction that enables an app as a write. This removes the cause.
- In the doorway, treat this one answer as "busy, ask again" for a few short attempts before the
  cleanup. This covers conductors that have not been upgraded.

Not measured: how often it happens, and which writer it collided with.
