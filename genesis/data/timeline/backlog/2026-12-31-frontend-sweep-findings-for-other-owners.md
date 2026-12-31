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

## Closes when

Each row is fixed, moved to its owner's own backlog, or declined, with the outcome written in the row.
