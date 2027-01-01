---
id: "backlog-key-revocation-and-recovery-request-are-refused"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Revoking your own key and asking for account recovery are always refused by our own validator"
slug: "key-revocation-and-recovery-request-are-refused"
written: "2026-12-22"
author: "gate lane, from a question by the Shem session"
status: "open"
priority: "high"
tags: [imagodei, recovery, key-revocation, account-close, coordinator-only, sweettest]
---

# Revoking your own key and asking for recovery are always refused

Two imagodei functions write a governance action on the lamad DNA. That DNA's own validator refuses
what they send:

| Function | Refusal |
|---|---|
| `create_self_revocation` | `gov_floor_ballot_format_failed: metadata.ballot_format is required for governance-action entries` |
| `create_recovery_request` | `gov_floor_threshold_failed: metadata.threshold.type (string) is required` |

Seen on a real conductor on 2026-12-22, on dev a7863dbea and with the vote author check applied, once
the tests mounted the DNA under its real role name `lamad`.

## What it means for a person

- **Closing an account.** The doorway closes the account and tries to write the closure to the person's
  own chain (`write_account_closed_revocation`, `doorway-service/src/routes/auth_routes.rs`). The write
  is refused, the doorway logs a warning, and the key is not revoked on the network.
- **Revoking a stolen key.** `handle_self_revocation` in `elohim-storage/src/api/account.rs` calls the
  same function, so by reading it returns an error. This route was not run.
- **Asking for recovery.** `create_recovery_request` cannot succeed, so nobody can vote on a request.

`create_revocation_request`, the way an emergency contact asks, was not run.

## Why nothing told us

- CI does not run these tests (`sweettests-ci-skips-and-twelve-that-fail`).
- Run by hand they failed earlier, on the outdated role name.
- With the name corrected they pass, because each returns `Ok(())` when the refusal mentions
  `gov_floor`, `threshold` or `ballot`. Their comments call it a known issue; no backlog row said so.

## What would close this

0. The rules on who may decide a recovery are still open (Shem session, 2026-12-22). Settle them before
   recovery requests are made to work; revoking one's own key does not depend on them.
1. The imagodei coordinator sends `ballot_format` and `threshold {type, m, n}` as the validator asks. This
   is a coordinator change, so the DNA hash stays. The validator is not loosened.
2. In the same commit, the three tests fail on any refusal.
3. A scenario closes an account and reads the revocation back from the network.
4. Decide what to do for accounts already closed, whose keys were never revoked.

## 2026-12-31: the doorway side of asking for recovery

Read in source. The doorway's three recovery routes answer 501, "not built" (`routes/auth_routes.rs`, near :4473, :4514
and :4562), so a person who forgot their password had no way forward on the sign-in page. The page now says, under
"Can't get into your account?", that this doorway can't reset a password or give an account back yet, and to ask the
people who run it. The server can set a new password for an administrator (`handle_reset_password`,
`routes/admin_users.rs`), but no page offers that. Those routes come after steps 0 and 1 above.
