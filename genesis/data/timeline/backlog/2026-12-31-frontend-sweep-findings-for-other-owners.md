---
id: "backlog-frontend-sweep-findings-for-other-owners"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "What the 2026-12-31 frontend sweep found outside the two app bundles: server answers, the doorway chip, quizzes, tests and the seeder"
slug: "2026-12-31-frontend-sweep-findings-for-other-owners"
written: "2026-12-31"
author: "claude (frontend sweep, operator-directed)"
status: "open"
priority: "medium"
area: "elohim-storage, doorway, sophia, a2o, seeder"
domain: "protocol"
relatedNodeIds:
  - "backlog-ci-governance-mechanism-accumulation-routes-not-in-manifest"
  - "backlog-community-directory-who-sees-whom"
cites:
  - genesis/data/timeline/backlog/ci-governance-mechanism-accumulation-routes-not-in-manifest.md
  - elohim/elohim-storage/src/http.rs
  - elohim/elohim-chrome-asset/src/omni-element.js
  - genesis/a2o/steps/content-lifecycle.steps.ts
tags: [frontend-sweep, honesty, server, a2o, sophia, seeder]
---

# Findings for other owners

The sweep could change `app/**` and content only. In each case below the page now tells the truth about
what it has; the cause is elsewhere. All were found by reading source, or by watching the app against a
recording of alpha, unless a row says otherwise.

## Server

### Row 1 — Five governance addresses exist and cannot be reached

Dispositions, proxy votes and override-proxy join the mechanism and accumulation routes already recorded
in `ci-governance-mechanism-accumulation-routes-not-in-manifest`: the handlers are written and the
storage route list does not declare them. Consequences: a person's governance profile never loads, and
every lesson and group page logs two 404s. Fix all five in the same change. When dispositions answer, a
404 will come to mean "no profile yet", so the words in `governance-disposition.component.ts` must change
with it.

### Row 2 — Things nobody measured arrive as zero

Network posture sends `storage_pressure: 0`. The cluster, peers and reciprocity views send zeros,
`online: false` and `last_sync_sec: 0`. Custodian metrics send `0.0`. The pages cannot tell "none" from
"not measured". Send null.

### Row 3 — Names are missing from answers people read

Cluster, peers and reciprocity send household ids and no names. Custodians have no display name, and an
alert's text contains the raw id.

### Row 4 — Answers with the wrong shape, or none

Human relationships come back in snake_case, against the boundary rule. Appreciations return event rows
where the client expects appreciations. `/api/v1/humans/{id}/collectives` answers 404 for Adam and
Matthew, so "In your household's care" can only say it could not load.

### Row 5 — Titles and standing cannot be asked for many at once

Opening a chapter costs one read per lesson, and each lesson that is not open logs two errors. A call that
takes a list of ids and returns title and standing would remove both.

### Row 6 — A search result's preview is cut from raw JSON

`elohim/elohim-storage/src/search/query.rs`. The page cleans it up. Build it from the text fields.

### Row 7 — The backup headline gives an instruction where a fact belongs

`elohim/elohim-facings/src/folds/resiliency.rs:206-231` says "invite another to help hold these" on a
page about one record, where nobody can invite anyone.

## The doorway

### Row 8 — "What this visit traded" replaces the app with raw data

The link in the page chip (`omni-element.js:503`) opens `/api/v1/receipt/…`, which always answers JSON.
Show it in the chip's panel.

### Row 9 — The chip comes before the page's own first link

A keyboard user meets it before "Skip to main content" on every page.

### Row 10 — The doorway's own sign-in page has two skip links and a home link with no name

`doorway/doorway-app`, toolbar component, on a phone.

- Added 2026-12-31, second sweep: it is on every `/threshold/` page, and the link also went to the wrong place. Its
  address resolved against `<base href="/threshold/">`, so pressing it left the page, and lost a half-filled sign-in
  form, for the landing page. The toolbar's sign-in and create-account buttons were under 44 px high.
- CLOSED 2026-12-31 by the page repair of the same day, which is not deployed yet. There is one skip link
  (`app.component.html`). Pressing it moves the focus to the page's own main part and leaves the address and a
  half-filled form alone. The home link is named "Doorway home", and the links in the header are at least 44 px high. A
  spec in `app.component.spec.ts` holds the skip link to this.

## Quizzes (the sophia repository)

### Row 11 — Each answer holds a hidden button that still takes focus

Five extra silent stops in every question. Add `tabindex="-1"`.

### Row 12 — The built file never registers the "discovery" way of scoring

It returns the choice with no score. The app now scores these itself. Register it in
`packages/sophia-element/src/umd-entry.ts`.

## Tests

### Row 13 — End-to-end runs leave their records in the public list

108 of the 140 public items recorded on alpha were "Family Governance / E2E content created by Matthew".
The clean-up in `content-lifecycle.steps.ts` swallows a failed delete. Report the failure and check the
row is gone. The existing rows are for the operator to remove. Do not hide them in the app instead.

### Row 14 — Some shared selectors name controls that are gone

`genesis/a2o/src/framework/pages/selectors.ts`: `THEME.TOGGLE`, `SHOW_DETAILS_TOGGLE` and `DETAIL_JSON`
for cluster and peers, and most of the `PROFILE` block. In `epr-content.page.ts`, `ensureSidebarOpen()`
waits for a toggle a path step no longer draws on a phone; fall back to `path-nav-explore-reopen`. The
reciprocity counterparty step should read `data-household-id`, because the page now shows a name.

The theme button now stands in the profile menu. In `features/elohim-core/chrome-preferences.feature`, two
`@wip` scenarios click `nav-theme-inline`; click `profile-bubble` and then `nav-theme-toggle` instead.
`THEME.TOGGLE` needs the same change.

## Content

### Row 15 — A path that lists only ids gets lesson names made from file names

"Governance Community Leader Readme". The pages now read each record's own title. The seeder should store
it: a tested change, with corpus checks, is ready at
`genesis/local-dev/frontend-sweep/patches/content-seeder.patch` on the steward's device. It was not
applied because the seeder was outside this work's agreed paths.

### Row 16 — The manifesto has nine links to files in this repository

Four open correctly in the reader. The rest need the document changed, and a check holds the app's copy
equal to it.

### Row 17 — The quiz definitions exist twice

`app/lamad/src/app/quiz-engine/instruments/*.ts` and the seed's `instruments/`. Nothing was found that
reads the seed's copies.

## For the steward to decide

### Row 18 — Who may open the operator's view at `/doorway`

Anyone can today, signed in or not.

### Row 19 — May the profile page ask for an account password

It does, when moving an account to a person's own device.

### Row 20 — Three framed apps ask for more freedom than others

`elohim-host-landing`, `evolution-of-trust` and `letter-to-dtpr` ask for `allow-same-origin`. Removing it
may break them, so it needs a try.

### Row 21 — The map asks an outside server for its tiles

`tile.openstreetmap.org` sees each visitor to `/map`. Say so on the page, or serve tiles another way.

### Row 22 — Unfinished pieces that nothing reaches

The forms for answering a challenge and for appealing, the recovery interview, and several quiz modes.
They were kept because they are unfinished and not superseded. About 28,900 lines in all are reached by
neither bundle.

Added 2026-12-31, second sweep: five shared identity elements in `app/elohim-elements/elohim-imagodei/src` that no page
uses: `introspection-panel`, `settings-palette`, and the three only those two use, `protected-tier-marker`,
`setting-control` and `steward-configure-banner`. A search by name found them only in their own package and its stories;
elements created by name while running were not checked. Use them or retire them.

## This device's tools

### Row 23 — The disk clean-up deletes a live worktree's installed packages after a lockfile edit

`classify_node_modules` in `genesis/agentic/bin/pool-lib.sh` calls a package folder stale when
`pnpm-lock.yaml` is newer than the folder. pnpm writes its done-marker only at the workspace root, so each
package inside the workspace is judged by its folder date alone, and an install that finds nothing to change leaves that
date as it was. Editing the lockfile is therefore enough to lose them, and reinstalling does not always
protect them. On 2026-12-31 the clean-up ran at 03:53 and 04:26 UTC (`pool.log`, `stale-node-modules`) and
most packages in a worktree with builds running were gone; the builds then failed with
"Could not resolve node_modules/elohim-core/…". The log names only `"target":"repo"`, so the link from
those two runs to these folders is inferred from the rule and the times.

Compare against the workspace root's marker, treat a worktree with live processes as in use, and log each
folder removed.

### Row 24 — The doorway forwards a household question to an address that does not exist

`doorway/doorway-service/src/routes/collectives.rs`, about line 276, builds `/db/humans/{id}/collectives`.
Storage serves the same reading at `/db/participations/{human_id}`. This is the 404 in row 4.

### Row 25 — Stewardship is stored under one kind of id and asked for under another

Shares are stored under `adam-firstman`; the page asks for `human-adam-firstman`. The page therefore tells
Adam he looks after nothing, although the data holds a share of his. Which id is right is for the storage
or seeder owner.

### Row 26 — Feedback, flags and reports reach nobody

They are stored, no page lists them and no one is told, yet anyone who asks the server can read them. The
app now says this before a person writes. Someone needs to own reading them, and who may read them needs a
decision.

### Row 27 — Four contributor records on alpha keep their old text after a new seed

`presence-about-us`, `presence-blockchaingov`, `presence-strong-towns` and
`presence-conversence-39-s-idealoom-platform`: the seeder gets "already exists" and moves on. Several more
are named after a web page and not the group ("Home", "About us").

### Row 28 — A framed app on `/deliver/evolution-of-trust` was an empty pane

Seen in captures against the recording, before and after the sweep, with no message. Whether the recording
blocked something the app needs was not established. Look at it on alpha.

### Row 29 — A peer refuses an app whose page names a file with a `?` ending

App build 1829 on dev (6d8114e075, 2026-12-31) was refused with `missing-asset:assets/fonts/google/google-fonts.css?v=2`.
The file was in the bundle; the check looks for a name that includes `?v=2`. The check is in
`elohim/elohim-storage/src/app_deliverability.rs` (`judge_deliverability`). The sweep no longer loads that
stylesheet, so its own build does not meet the fault, but the next address with a `?` will.

**More, 2026-12-31.** The lookup is `shell_asset_refs`, which keeps the linked path with its query, while a browser drops the query when it
asks for the file. Cure: drop the `?` and `#` parts before the lookup, with a test. This restarts alpha storage. A second, cheap cure: the
local app packager said "package checks passed" for this bundle, so run the same judgement there and in the `elohim-app` gate. The fault would
then show before the push and not after the deploy.

### Row 30 — The font copy step makes files no page uses

`app/elohim-app/scripts/fetch-fonts.sh` copies Font Awesome, Material Icons, Noto Sans and Source Sans 3. The
pages now take their fonts and icons from the design library, and the app's build leaves `src/assets/fonts` out.
The root `Jenkinsfile` still runs the step, and the orchestrator's suite tests it. When the script goes, its
test, its four packages, its licence file and those two callers go with it.

### Row 31 — An app build goes red on the refusal of the build before it

App build 1830 (58831b1a89, 2026-12-31) ended `app_bundle_cannot_boot`, naming `google-fonts.css?v=2`. That page
does not name the file; build 1829's did. `scripts/ci/verify-app-adoption.sh` asked matthew right after publishing
and read the refusal still standing for 1829's release. Minutes later matthew, adam and jessica all reported 1830's
release `uhCkk-VIBHoP…` applied, and alpha served it. The script matches the release id for `applied` but not for
`refused`. The refusal itself names no release, but its row does: `resolvedHead.cid` is the head that check judged
(`elohim/elohim-storage/src/services/release_adoption/state.rs`).

- Cost: any build that follows a refused one can go red, and the seeding that waits on it is skipped.
- Fix: in `classify`, count `app_bundle_cannot_boot` only when `row.resolvedHead.cid` is the release being verified;
  otherwise it is `pending`. The test's refused row needs a `resolvedHead`.
- Done when: a test gives the script an older release's refusal, then `applied`, and it exits 0.

**Later, 2027-01-01.** The fix in `classify` is in (`1e0eb3ef64`). Still open: `scripts/ci/verify-app-adoption.test.sh` is named by no gate or
CI step that a search found. Wanted: the gate that covers `scripts/ci` runs it.

### Row 32 — Opening one lesson a few times in a minute gets a page with no styles

The doorway refuses a source (429) past 600 counted requests in 60 seconds (`edge_guard_config`,
`doorway/doorway-service/src/server/membrane.rs`). Its note says a page makes 3 to 5. Measured on alpha on
2026-12-31, one signed-out opening of `/lamad/path/foundations-christian-technology/step/32` made 159: 116 for the
Evolution of Trust game's own files, 27 content reads, 4 fonts, 4 app files, 8 others. About four openings in a minute
reach the limit. The page then arrives without its stylesheet or scripts, so it looks broken and no button works.
The only refusals in three days of `doorway_membrane_verdict_total` were in two hours when this sweep was loading pages.

- `is_static_asset` expects `main.<hash>.js`; the build writes `main-<hash>.js`, `styles-<hash>.css` and
  `polyfills-<hash>.js`, so they count. `/lamad/media/` fonts and `/apps/<id>/` files count too.
- Lamad asks for the seven related items twice, once for the list and once for the small map.
- Not checked: whether visitors behind one ingress share a count. `client_ip_from_xff` falls back to the peer address
  when `X-Forwarded-For` holds a single address.
- Done when: ten openings of that lesson in a minute from one address are all answered, and a flood is still refused.

- Outcome on 2027-01-01: fixed, as far as a visitor can see. On alpha at `1528cabe79`, ten signed-out openings of that
  lesson from one address in 59 seconds, each with an empty cache, got 1573 answers, none of them a 429 and none an
  error, and every page had its styles. Whether a flood is still refused was not tried on alpha.
- Left open: in openings 2 to 5 of that run the game had not appeared when the page was closed, about 6 seconds after it
  was opened. Openings 6 to 10 had it, and five visits about 15 seconds apart, right after, each had it within 3.1
  seconds. The cause is not known.

## The doorway's own pages: what its server sends

Found on 2026-12-31 in the second sweep, of `/threshold/` (dashboard, landing, account, sign-in). Each cause below
was read in the Rust on that day. Paths without a folder are under `doorway/doorway-service/src/`. "Meanwhile" is what
the pages do after the repair of the same day, read in their templates; that repair is not deployed yet. "The
dashboard" is the doorway's own, at `/threshold/dashboard`. The main app has a second one at `/doorway`.
Row 33 was used and withdrawn, so these start at 34. Permission checks are not covered here: see habit
`operator-dashboard-under-standing`.

### Row 34 — Most dashboard figures about people and machines are fixed numbers

A person sees 0 people, 0 content, 0.0% trust, impact and delivery, idle processors and memory, and "1 of 1 online".

- `routes/admin.rs`, `handle_cluster_metrics`: every total starts at 0 and is filled only from `social_metrics`. Its one
  writer, `update_heartbeat_with_metrics` (`orchestrator/mod.rs:153`), has no caller, and neither has
  `process_heartbeat` (`orchestrator/heartbeat.rs:95`).
- `handle_resources` in the same file writes used, percent and connections as literal zeros, and copies "available"
  from "total".
- `orchestrator/node_bootstrap.rs:159-160`: storage 0.0 and bandwidth 1000 are constants. Memory is the host's
  (`/proc/meminfo`), not this container's limit. Processor cores are real.
- The one listed node is the doorway itself. It is marked online at start and nothing marks it down; its score of 0.5
  is the starting value (`orchestrator/mod.rs:145`). `/admin/resources` answers for this one process under the name
  of a cluster.
- Meanwhile: the dashboard leaves out the totals, the scores and the gauges, and shows what `/status.json` and
  `/admin/self-healing` measure. Of this answer it keeps the processor cores and the memory "in the whole machine", and
  says that how much is in use is not measured. The listed node stands under "Technical details" as "Not checked since".
  The main app's `/doorway` page no longer reads `/admin/nodes` or `/admin/cluster`. In place of "Devices up: 1 of 1" it
  shows how many of the doorway's node connections are without trouble, from `/admin/self-healing`.
- Closes when: an unmeasured figure is sent as null, memory is read against the container's limit, and either
  heartbeats are recorded or the social totals are removed from the answer.
- Related: habit `liveness-has-one-source` (red) for "is it here now"; `hub-enablement-dial-readiness-2026-06-21` rows
  B1, B2 and C3 for capacity and for finding other nodes. Severity: medium.

### Row 35 — The doorway keeps a list of custodians that nothing fills

A person sees 0 registered, 0 healthy and 0.0% success. `register_custodian` and `register_commitment`
(`services/custodian.rs:382`, `:704`) are called only by tests, yet a check runs over the empty list every 60 seconds
(`spawn_health_probe_task`, started in `server/http.rs`). A success rate with no checks is sent as 0.0. The "No Blob Fan-Out" rule in
`doorway/CLAUDE.md` says the doorway does not choose who holds a file, so the list is unlikely to be filled.

- Meanwhile: no page reads the list. The main app's `/doorway` page has lost its card "Who keeps copies", which told its
  reader "No one keeps copies for this doorway yet".
- Closes when: the service, its timer and `/admin/custodians` are retired.
  `routes/stream.rs:184` still asks the list for addresses and always gets none, so it goes in the same change.
  Severity: low.

### Row 36 — The dashboard's live connection carries one message and then nothing

The page said "Connected" while no figure came that way. Each connection makes its own hub
(`routes/dashboard_ws.rs:373`), and `start_heartbeat_task`, `broadcast_node_update` and `broadcast_cluster_update` have
no callers. If they did, their fields would leave as snake_case (`:74-92`) and the page reads camelCase.

- Meanwhile: the dashboard reads its figures over HTTP and says nothing about a live connection.
- Closes when: `/admin/ws` is retired, or one shared hub sends real changes in camelCase. Severity: low.

### Row 37 — Two dashboard answers name the wrong thing

- `routes/admin.rs`, `handle_capabilities`: `federation` is `state.nats.is_some()`, the same test as `nats`. Federation
  uses the peer list and the shared registry, so a doorway without the message bus would read as not federating.
  Derive it from the doorway's identity and peers.
- The same answer says whether a part existed at start-up, not whether it works now. Name it so.
- `handle_route_registry` in the same file overwrites `stewardUrl` for each route, so it names the last storage peer in
  the list and gives that one peer credit for every route. Send one entry for each peer with its own count.
- Meanwhile: the dashboard does not list federation among the parts. The others stand in a closed list, "What was set up
  when this doorway started", which says that a part set up may still not be working. The address is not shown, and the
  count of routes says that each is counted once for each node that offers it.
- Severity: low.

### Row 38 — The list of accounts cannot be sorted, searched or filtered correctly

All in `routes/admin_users.rs`.

- Dates leave as `d.to_string()` (`:1718-1719`, `:1742-1752`), which is not a standard form. The browser could not
  read them and the table broke on the first real account. `account_stamp` in `routes/auth_routes.rs` already writes
  the right form for the account page; use it here.
- The page's names for permission, active, created and storage are not stored names, so those sorts did nothing. Accept
  a short list of names and refuse others.
- Search for plain text: a search with `+` or `(` in it finds nobody.
- The over-quota filter runs after the page of 20 is cut, while the total is counted before it (`:781-838`). The total
  is wrong and pages come back nearly empty. Put the test in the query.
- Meanwhile: the page reads both date forms, sends stored names and escapes the search text. Its quota filter is
  removed.
- Closes when: all four are done and a test reads the dates back as RFC 3339. Severity: medium.

### Row 39 — Use and last sign-in are shown as measured when they are not

Everyone's account page said 0% of storage, queries and bandwidth, and an administrator read the same for everyone. The
doorway does not measure use yet, so it should send nothing there and not zero. The date of the last sign-in is not
recorded either (`last_login_at`).

- Meanwhile: a person's account page says what is allowed, and that the doorway does not measure use yet. In the main app
  it says "Not measured" beside what is allowed. The
  administrator's page shows what is allowed and no longer offers the reset. "Last
  signed in" is left out when no date is sent; the main app's profile says "Not recorded".
- Closes when: requests are counted for the person who made them, the daily count starts again each day, the answer
  sends `last_updated` or null so that "none" differs from "not measured", and sign-in writes `last_login_at`.
- When it does, look at the `@wip` scenario "A brand new account reads as nothing used rather than as nothing known"
  in `genesis/a2o/features/auth/hosted-human/03-my-account.feature`: it is true only once usage is measured.
- Related: row 2, the same fault in storage's answers. Severity: medium.

### Row 40 — The counts of accounts by stage include people who have left, and read a failure as none

- `routes/admin.rs`: the count of accounts ever registered includes closed ones. The count of hosted places takes every
  account that still names a conductor. An administrator's delete (`routes/admin_users.rs:1288-1299`) does not clear that
  name. A person's own closing does not either (`close_account_row_update`, `routes/auth_routes.rs:439`), although it
  withdraws the hosting promise and tries to remove the hosted cell. So people who have left still hold a place in it.
- The counts of the later stages do not leave out closed accounts either.
- Each count that fails is sent as 0. With no database, some answers say 200 with a total of 0 and others say 503.
- Meanwhile: the page shows the counts with plain names and no "conversion rates". It says that every stage but the first
  still counts closed accounts. It leaves them out of the people ready to move, so that count can be higher than the
  names below it. The Overview shows "People with a current hosting promise" instead. A failed count still reads as none.
- Closes when: the counts leave out closed accounts, a delete gives back the hosted place, either way of leaving clears
  the conductor's name once the cell is removed, and an answer that could not be counted is null or 503.
  Severity: medium.

### Row 41 — "Graduated" is answered even when the person's hosted place was not removed

`handle_force_graduation` (`routes/admin_conductors.rs:729-829`) clears `conductor_id`, then tries to remove the hosted
cell. If the removal fails it logs a warning and still answers `graduated`. The doorway finds the places it still has to
give back by that same mark, which is already gone, so nobody is told and the place counts as given back. Read in
source; not run.

- Meanwhile: the page can only repeat the server's answer, and says "Given back".
- Closes when: the place is cleared after the removal succeeds, or the answer says the removal is still owed and the
  account stays on the clean-up list.
- Related: habit `graduates-onto-own-key` (red); `doorway-registry-prune-matches-app-id-only`. Severity: medium.

### Row 42 — Federation answers use the wrong field style, and the peer table has no peers in it

All in `routes/federation.rs`.

- `FederationDoorwaysResponse`, `DoorwaySummary`, `FederationPeerConfigEntry` and `FederationPeersConfigResponse` have
  no `rename_all`, so `self_id` and `doorway_id` leave Rust in snake_case, against the boundary rule. The page read the
  other spelling and never marked "this doorway". Other doorways read the same answer, so change readers first.
- `project_p2p_peers` (`:328`) builds a single row, from the storage node's own id. State, delay and byte counts are
  not sent. The true number of connected peers is sent beside it. Storage's `/p2p/status` already carries samples for
  each peer (`transportPaths`, `elohim/elohim-storage/src/http.rs:5346`).
- "Reachable" for a configured peer means only that it is in the saved list, and that list is kept when every fetch
  fails (`services/federation.rs:1842`).
- Peers added or removed by hand live in memory (`services/federation.rs:1715-1742`) and are lost at a restart.
- Adding a peer forgets the others: `handle_admin_add_federation_peer` (`:502`) asks `refresh_peer_cache` about the new
  address alone, and that replaces the whole saved list when the new one answers.
- Removing a peer also drops every doorway learnt through it (`:570-572`), until the next full look-up.
- Meanwhile: the page maps both styles and shows the number of other storage nodes connected as one figure. It says that
  a change lasts until a restart, and that "Found" is from the last time one answered. After adding a peer it asks for a
  full look-up. After removing one it does not.
- Closes when: the answers are camelCase, rows describe other peers or are removed, "reachable" carries the time of the
  last answer, adding or removing one peer leaves the others known, and the peer list survives a restart.
- The fixed word "online" for each doorway is recorded in `doorway-registry-ttl-unenforced-no-heartbeat`.
  Severity: medium.

### Row 43 — The Topology answer reports checks that were never made

`services/dashboard_topology.rs`. `build_public_surface` ignores the address it is given and returns "name resolves",
"certificate invalid" and "reachable from outside" as fixed values. `collect_storage_stewards` returns an empty list.
Delay is 0, "shared items" is 0, "online" is true, and direction is one fixed word. "Projected" and "known" are the
same number. The hit rate is real but covers the time since the doorway started, not 24 hours. The name comes from
`DOORWAY_HOSTNAME`, which no manifest in this repository sets, so it reads "localhost".

- Meanwhile: no page reads this answer. The dashboard has a closed list, "What this doorway does not check yet", with
  "Not checked" or "Not measured" for each. The hit rate stands on the Overview, from `/status.json`.
- Closes when: each field is measured or null. The view's types and its schema change together, and the a2o topology
  steps with them. `features/resilience/observable-distribution.feature:129` reads that list, and changes when
  a field is measured. `doorway-substrate-stats-unmeasured-not-zero` states the same rule for `/status`. Severity: high for whoever
  reads the answer directly, because an operator could act on "reachable" or on "certificate invalid".

### Row 44 — The health answer says "online" and "open" without looking

- `routes/health.rs`: the status can read "online" when the conductor is not connected. Only a failing storage
  connection changes it.
- `routes/health.rs:789`: `registration_open` is a fixed true. A doorway has no way to close registration.
- `StatusResponse` in `routes/status.rs` has no name for the doorway, so the landing page has only its address; and
  `version` is the crate's version, the same for each build. The real build is in `compute.build`.
- Meanwhile: the landing page and the header stop offering an account if `registrationOpen` is ever false. The landing
  page also reads `/status.json`, so it says "Online, but not everything is working" when no conductor or no storage
  answers, and "Not known whether everything is working" when there is no health answer. It is headed "A doorway to
  Elohim", with the address.
- In the main app no doorway is called "online" or "open" before it has answered `/health`: not one from the built-in
  list, the workspace's own, one learnt from another doorway, or one known only by its address. The profile page says
  "Not checked yet" for a doorway nobody has asked, where it said "Could not be reached".
- Closes when: the status follows the conductor in every mode, registration is a setting, and an operator can name the
  doorway. Severity: medium.

### Row 45 — The sign-in and account pages cannot learn four things they need from the doorway

- Which app sent the person. The doorway knows its registered apps and their allowed return addresses
  (`get_registered_clients`, `db/schemas/oauth_session.rs:137`), but no answer gives an app's name, so the page can
  only show names it was built with. A public read of the name, and whether a return address is allowed, would do.
- How to say no. No route returns `access_denied` to the app, so the page has no true "Cancel".
- Why a person's own node is missing. `handle_portal_host` (`routes/auth_routes.rs`, about 5445-5463) answers
  `reachable: false` with no hosts both when there are none and when storage could not be read.
- That a sign-in has ended. `handle_authorize` (`routes/auth_routes.rs:4817`) answers a page's own request that carries
  an expired sign-in with a redirect to the sign-in page (302), not with 401. It already tells such requests apart, but
  only when they succeed.
- Also: `handle_register` (`routes/auth_routes.rs:1565`) replaces only an exactly empty display name, so a name of
  spaces is stored.
- Meanwhile: an app the page has no name for gets neither Continue nor the form. There is no "Cancel"; a link back to the
  app stands there only when the app is at this same address. When the node lookup fails, the account page says nothing
  about a node. The page takes a redirect as an ended sign-in, and trims the name itself.
- Closes when: the four answers exist and a name of spaces is treated as empty. Severity: medium.

### Row 46 — Every doorway is "Emerging", because nothing raises the level

The level is written as "Emerging" at registration
(`elohim/holochain/dna/infrastructure/zomes/infrastructure/src/lib.rs:411`). `update_doorway_tier` (`:1006`) would raise
it after 7 days at 95% uptime, but nothing found in this repository calls it. Calling it would not help yet: it reads
daily summaries from `get_doorway_summaries` (`:874`), which always returns an empty list, so the answer is "Emerging".

- Meanwhile: the page does not show the level.
- Closes when: daily uptime is recorded and read, and the doorway then calls the update on a schedule; or the level is
  retired. Severity: low.

### Row 47 — The answer about the doorway's own health leaves out what explains it

`/admin/self-healing`, composed in `routes/self_healing.rs`.

- A node reads "Degraded" both when it was lost and is being tried again (`record_reconnect`,
  `elohim/elohim-compute/src/peers.rs:87`) and when it is connected but once fell behind (`main.rs:1508`); the second
  stays until the next reconnection. The doorway holds the reason in words, and the answer drops it.
- It sends `caughtUp`, which storage's own comment says is not a sign of agreement
  (`elohim/elohim-storage/src/p2p/projection_reconcile.rs:2085`), and leaves out `converged`, `sweeps` and `peersAsked`,
  which are. Without them a 0 can mean "nothing differs" or "nothing was compared".
- Of the pages it draws it sends the total and the share that stalled or timed out. Pages that failed or came out empty
  are counted (`elohim/elohim-render/src/stats.rs`) and not sent.
- `available` is the room left for writes only, while `shedTotal` counts reads and writes that were refused. Visitors
  refused by the request limit are in neither; they are only in the metric `doorway_membrane_verdict_total`.
- Meanwhile: the dashboard says "Reconnecting or behind", takes the comparison from storage's `/p2p/status` and says "Not
  compared yet" when nothing was, says that failed and empty pages are not told apart, and does not use `available`.
- Closes when: the answer carries the reason, the three comparison fields, the failed and empty pages, and room and
  refusals for reads and writes apart. Severity: low.

### Row 48 — A doorway's account domain is not proven

The doorway works out its account domain from its own address (`gateway_domain`, `routes/auth_routes.rs`), and the pages
use the same rule. Nothing yet proves that a doorway may speak for the domain it shows.

- Meanwhile: where a doorway's name and address differ, the pages show the address too, and links name the address. The
  doorway picker warns when two doorways share a name. At sign-in a doorway at the exact address comes first, and when
  several claim a domain without one the page offers no link and says why.
- Closes when: a doorway proves its domain, for example with a record at that domain that names its signing key, and an
  unproven claim is not listed under that name. Changing the validation moves the DNA hash. Severity: medium.
- Related: `doorway-portal-domain-suffix-not-submitted`, for how a typed name meets the domain.

### Row 50 — An administrator can delete, deactivate or demote themselves, even as the last one

One click on the wrong row can leave a doorway that nobody can administer.

- Meanwhile: the dashboard marks the reader's own account "You" and offers no change to it there.
- Closes when: the doorway refuses each of the three for the caller's own account, and refuses to delete, deactivate or
  demote its last active administrator. Severity: medium.

### Row 51 — The node's own sign-in page has no gate and is published by hand

`app/imagodei-portal` is served at `/auth/portal`. No `build-manifest.json` names it, so no gate and no pipeline runs its
137 tests, its type check or its build. The bytes people get are the bundle pinned in `genesis/blobs/manifest.json`,
which was last changed before the page repairs of 2026-12-31. A landing on `dev` therefore changes nothing a person sees.

- Meanwhile: its tests, type check and production build were run by hand for those repairs, and pass.
- Closes when: a gate project covers the page, and a landing that changes it also builds and publishes it, or says
  plainly that it did not. Severity: medium.

## Stories about the doorway's own pages

### Row 49 — Stories that still describe the old doorway pages

The pages at `/threshold/` changed on 2026-12-31 and the stories did not: a `.feature` file goes through the blind-reader
loop, which that repair did not run. Each line was compared with the page's template on that day; none was run. Story
paths are under `genesis/a2o/features/`, step paths under `genesis/a2o/`. "Step too" means the words are also a step's own
text, in the file named, and both change in one edit.

- `auth/hosted-human/06-reaching-the-app.feature`. No step exists for line 104 yet.
  - :48 `("Hosted via" and the doorway's own name)` → `("This page comes from" and the doorway's address)`
  - :104 → `And the trust chrome reads "This page comes from" and names doorway "alpha"`
  - `auth/hosted-human/README.md:181` → `- the trust chrome reads "This page comes from" and names doorway "X"`
- `auth/threshold-login-domain-scoping.feature`. The steps stay.
  - :24 → `Scenario: Identifier input keeps only my name once I leave the field, if I paste my whole address`
- `auth/agency-pipeline-coherence.feature`
  - :8-9 `"Agency Pipeline" with steps {hosted, key_export, install_app, steward}` → `"Your journey" with the steps Hosted,
    Your own key, Your own device and Steward`
  - :17-29 and :38-46, the two `@wip` notes: delete. The page names "Hosted Steward" and the doorway's address, does not
    tick Steward early, and marks Hosted as where a hosted person is. Drop the `@wip` tags only after a run.
  - :52 → `And the page offers to move the account onto my own node, with my own key as the next step`. Step too:
    `steps/auth/agency.steps.ts:901`.
- `auth/hosted-human/03-my-account.feature`, all `@wip`, no steps yet. The doorway sends 0 for use it never counts
  (Row 39), so the page shows what is allowed and says once that use is not measured yet.
  - :95 → `Scenario: A brand new account says its use is not measured yet, and still shows what it may use`
  - :99 → `Then the account page says that use is not measured for each thing the doorway spends`, and the same words at
    `auth/hosted-human/README.md:201`
  - :100 `And the doorway answers that nothing has been used on that account`: delete, with `README.md:205`
  - :89-91 ask for the use itself. They stay as they are, and stay `@wip` until Row 39 closes.
- `dataplane/doorway-humans-served.feature`
  - :31 `Zero and dash are different answers. A dash means` → `Zero and "Not measured" are different answers. "Not
    measured" means`
  - :84 → `Then the humans-served card shows 0 rather than "Not measured"`. Step too:
    `steps/dataplane/humans-served.steps.ts:592`.
- `auth/recovery/recovery-m5-doorway-handoff-to-steward.feature`
  - :18, :21 and :29 `"Manage from your steward →"` → `"Open on my own node"`, the button's name on the doorway's account
    page. The steps then find it by name. First point the step `I navigate to doorway/account`
    (`steps/ui/account-m5.steps.ts:300`) at `/threshold/account`: it opens `/account`, which is the main app's page, and
    there the button still says "Manage from your steward".
- `delivery/spa-bundle-delivery.feature`. `/threshold` opens the landing page; the dashboard is `/threshold/dashboard`.
  - :101 → `Scenario: /threshold is still accessible as the doorway's own pages`
  - :105 → `Then the response is the doorway's own pages`. Step too: `steps/mesh/spa-bundle-delivery.steps.ts:362`.
- `resilience/observable-distribution.feature:129-135`. Changed on 2026-12-31 with its steps and page object, because its old
  words claimed a snapshot that no page shows (Row 43) and passed all the same. The scenario now reads the words on the page.
  It was not run. A blind reader read the whole file once on 2026-12-31. Its one finding in the changed scenario, a comment
  that seemed to contradict the step above it, is fixed. Its verdict on the file is REVISE, for older parts this change did not
  touch, and those findings are open for the story's owner: the feature names only an operator while many scenarios serve a
  learner; doorway, shefa, EPR, commons reach, the omni toolbar and shem are never explained; Act III is never defined; and
  "I", Matthew and "the operator" are not told apart.
- `peer-oauth-portal/rp-consent.feature:9` (`@wip`) names an app, `graphos-designer`, that `doorway-service/src` does not
  mention. It cannot pass until that app is registered, or the story names one that is.
- Closes when: each line is changed or declined, through the blind-reader loop. Severity: low.

## Closes when

Each row is fixed, moved to its owner's own backlog, or declined, with the outcome written in the row.
