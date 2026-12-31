---
id: "backlog-security-browser-bundle-ships-doorway-api-key"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "The public app bundle carries the doorway's shared Authenticated API key, so anyone can hold signed-in standing without being a person"
slug: "security-browser-bundle-ships-doorway-api-key"
written: "2026-12-31"
author: "claude (frontend sweep, operator-directed)"
status: "open"
priority: "medium"
area: "doorway/auth"
domain: "protocol"
ci_status: none
jobs: [elohim-app, elohim-edge]
relatedNodeIds:
  - "backlog-security-doorway-devmode-auth-bypass"
  - "backlog-security-doorway-auth-required-unenforced"
cites:
  - genesis/docs/superpowers/specs/2026-06-03-admin-key-lifecycle-dev-to-production.md
  - genesis/data/timeline/backlog/security-doorway-devmode-auth-bypass.md
  - app/elohim-app/src/environments/environment.prod.ts
  - doorway/doorway-service/src/auth/http_permission.rs
  - doorway/doorway-service/src/routes/elohim_agent.rs
tags: [security, auth, doorway, api-key, browser-bundle, secrets-in-repo, operator-decision]
---

# A key in a browser bundle is a public key

**Root fact.** Every elohim-app build compiles in a doorway API key (`proxyApiKey` and
`client.apiKey` in `app/elohim-app/src/environments/environment*.ts`). It is the same string the
doorway manifests declare as `api-key-authenticated`: the production build's key matches
`prod.yaml`, and the alpha and staging builds' key matches both `alpha.yaml` and `staging.yaml`.
Anyone who loads the app, or reads the repository, has it.

It is **not** the admin key. `api-key-admin` is a different value and is in no bundle.

## What the key grants

`extract_http_permission` (`doorway-service/src/auth/http_permission.rs`) accepts it in an
`X-API-Key` header and answers `Authenticated`: signed-in standing with no person behind it.

- **Agent compute.** `routes/elohim_agent.rs` admits any `Authenticated` caller to the agent proxy.
  Its own contract says compute is "only for real people in the network, not anonymous traffic".
  Where the sidecar runs on a paid model key, this is a way to spend the steward's money.
- **Conductor admin socket.** `/hc/admin` at that level allows `generate_agent_pub_key`,
  `grant_zome_call_capability`, `issue_app_authentication_token`, `dump_full_state` and others
  (`auth/permissions.rs`). A browser cannot set the header on a WebSocket; any other client can.

## Two things that make it worse

- **The app puts the key in addresses.** `holochain-client.service.ts` and both
  `projection-api.service.ts` files append `?apiKey=`. No doorway code found reads that parameter
  for permission, so it buys nothing and leaves the key in logs and histories.
- **The secrets beside it are in the repository too.** `prod.yaml`, `alpha.yaml` and `staging.yaml`
  hold `api-key-admin` and `jwt-secret` as `stringData` values; prod's are `CHANGE-ME` placeholders.
  The admin-key lifecycle spec §6 already rules that these must never be live.

## Not established

- Whether any live doorway accepts these values. Nothing was sent to one; the match above is
  between files in the repository, and an operator may have replaced a live secret by hand.
- Whether anything still depends on the browser sending the key.

## Why this is not urgent now

Steward's word, 2026-12-31: "I know we have issues, we store no pii nor host anyone else atm."
The dev posture is consistency over rotation (the lifecycle spec §1). The live exposures today are
the agent compute spend and the conductor operations above.

**Raise this to critical before** any of: hosting a person other than the steward, storing personal
data, or resuming the production doorway (`prod.yaml` is marked paused).

## The fix shape

1. Take the key out of every browser environment, and delete the `?apiKey=` plumbing in both apps.
   A browser proves a person with a bearer token or it is a visitor. Check first that no public
   read relied on it.
2. Then replace `api-key-authenticated` on every doorway. In the other order, open tabs keep using a
   key that is still valid. Prefer retiring the shared Authenticated key: a shared string cannot be a
   person, so nothing should be able to earn `Authenticated` with one.
3. Move `api-key-admin`, `api-key-authenticated` and `jwt-secret` out of `stringData` to a sealed
   source, and have the deploy refuse a value beginning `CHANGE-ME`. Values already in git history
   count as published: replace them, do not reuse them.

## Closes when

- A built bundle holds no doorway key, held by a check in the app's existing lint or build gate that
  fails when an environment file gives one.
- The old values are refused by every running doorway: the agent route answers 401 to them.
- No manifest in the repository holds a live secret value.
