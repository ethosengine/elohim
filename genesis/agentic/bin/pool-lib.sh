#!/usr/bin/env bash
# Shared helpers for the cargo target pool's pre/post-flight hooks and
# operator CLI. Sourced, not executed.
#
# Design: genesis/docs/plans/cargo-target-pool-design.md
#
# Architecture (post user feedback): hooks-only. No wrapper, no per-cargo
# holder file. Cargo's intra-target advisory lock handles concurrency
# within a slot. The hooks handle worktree stewardship + emit the slot
# path to the agent so they know which CARGO_TARGET_DIR to set.

# Where the pool lives: the variable; else the workspace container's `/projects` pool when that
# tree exists (unchanged, and no process is started); else the place this device saved in its
# layout (`CARGO_TARGET_POOL_ROOT=<dir> epr device layout save --field cargoPool`), so a person's
# own machine needs no variable in every shell. A device with neither keeps the old default and
# fails as before, naming the path. POOL_HOST_DEFAULT exists for tests.
POOL_HOST_DEFAULT="${POOL_HOST_DEFAULT:-/projects/.cargo-target-pool}"
pool_root_from_layout() {
  command -v python3 >/dev/null 2>&1 || return 1
  timeout 3 "${EPR_BIN:-epr}" device layout show --json 2>/dev/null |
    python3 -c 'import json,sys; print((json.load(sys.stdin).get("cargoPool") or {}).get("path") or "")' 2>/dev/null
}
if [ -n "${CARGO_TARGET_POOL_ROOT:-}" ]; then
  POOL_ROOT="$CARGO_TARGET_POOL_ROOT"
elif [ -d "$POOL_HOST_DEFAULT" ]; then
  POOL_ROOT="$POOL_HOST_DEFAULT"
else
  POOL_ROOT="$(pool_root_from_layout || true)"
  [ -n "$POOL_ROOT" ] || POOL_ROOT="$POOL_HOST_DEFAULT"
fi
# The parent repository: the variable; else the session's project; else the workspace container's
# checkout when it exists; else the main checkout this file belongs to, so a person's own machine
# needs no variable. POOL_PARENT_DEFAULT exists for tests.
POOL_PARENT_DEFAULT="${POOL_PARENT_DEFAULT:-/projects/elohim}"
pool_parent_from_here() {
  local common
  common="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" &&
    [ "${common##*/}" = ".git" ] && printf '%s\n' "${common%/.git}"
}
POOL_PARENT_REPO="${POOL_PARENT_REPO:-${CLAUDE_PROJECT_DIR:-}}"
if [ -z "$POOL_PARENT_REPO" ]; then
  [ -d "$POOL_PARENT_DEFAULT" ] || POOL_PARENT_REPO="$(pool_parent_from_here || true)"
  POOL_PARENT_REPO="${POOL_PARENT_REPO:-$POOL_PARENT_DEFAULT}"
fi
POOL_WORKTREES_DIR="${POOL_WORKTREES_DIR:-$POOL_PARENT_REPO/.claude/worktrees}"

pool_root() { echo "$POOL_ROOT"; }
pool_log_path() { echo "$POOL_ROOT/pool.log"; }
pool_orphan_log() { echo "$POOL_ROOT/orphan-worktrees.tsv"; }
pool_steward_log() { echo "$POOL_ROOT/steward.log"; }

pool_init() {
  mkdir -p "$POOL_ROOT/family"
  [ -f "$(pool_log_path)" ] || : > "$(pool_log_path)"
  [ -f "$(pool_orphan_log)" ] || : > "$(pool_orphan_log)"
  [ -f "$(pool_steward_log)" ] || : > "$(pool_steward_log)"
}

now_iso() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# Walk up from $1 finding the dir that contains .git (file or dir).
find_worktree_root() {
  local d
  d="$(cd "${1:-$PWD}" 2>/dev/null && pwd -P)" || return 1
  while [ "$d" != "/" ] && [ -n "$d" ]; do
    [ -e "$d/.git" ] && { echo "$d"; return 0; }
    d="$(dirname "$d")"
  done
  return 1
}

# Family heuristic: env override → .family file → the family this worktree
# recorded → branch prefix (recorded on first use) → fallback.
#
# The record (backlog row 18): the first family derived from a real branch is
# written to <git-dir>/cargo-pool-family, which is per worktree, untracked and
# removed with the worktree. Later reads return it, so a branch rename, a hand-
# over under another prefix (claude/<name>, self/<name>) or a detached head in
# the same worktree keeps building in the warm family instead of a cold one.
# A worktree with no record derives exactly as before, so every existing family
# keeps resolving for the branch that made it. A detached head never writes a
# record (a rebase must not move a worktree into its basename family). To let a
# worktree follow its branch again: rm "$(git rev-parse --git-dir)/cargo-pool-family".
FAMILY_RECORD_NAME="cargo-pool-family"

# One path component under the pool: a conservative charset, no `/`, no
# whitespace, never `.`/`..`, never a leading `-`. Every existing family
# (brit-noise-20261112, epr-1100-f664a1bfb, as-integrate, …) and flattened
# workspace name (projects__elohim__.worktrees__…) matches. Bash ERE `$` is end
# of string, so an embedded newline fails. Mirrored by cargo-disk-guard.py.
pool_component_ok() {
  local LC_ALL=C  # a range follows the locale: under en_US.UTF-8 `A-Za-z` takes `é`
  [[ "${1:-}" =~ ^[A-Za-z0-9_][A-Za-z0-9._-]{0,199}$ ]]
}

# Trim leading and trailing whitespace only; inner whitespace stays (and fails).
pool_trim() {
  local s="$1"
  s="${s#"${s%%[![:space:]]*}"}"
  s="${s%"${s##*[![:space:]]}"}"
  printf '%s' "$s"
}

# A source that offered a family it may not have: said on stderr, never used.
pool_family_reject() {
  printf 'cargo-pool: ignoring family %q from %s (expected one path component of [A-Za-z0-9._-])\n' "$1" "$2" >&2
}

detect_family() {
  local wt="$1" v
  if [ -n "${CARGO_TARGET_POOL_FAMILY:-}" ]; then
    v="$(pool_trim "$CARGO_TARGET_POOL_FAMILY")"
    if pool_component_ok "$v"; then echo "$v"; return; fi
    pool_family_reject "$CARGO_TARGET_POOL_FAMILY" CARGO_TARGET_POOL_FAMILY
  fi
  if [ -f "$wt/.family" ]; then
    v="$(pool_trim "$(cat "$wt/.family" 2>/dev/null || true)")"
    if pool_component_ok "$v"; then echo "$v"; return; fi
    [ -n "$v" ] && pool_family_reject "$v" "$wt/.family"
  fi
  local gitdir record=""
  gitdir="$(git -C "$wt" rev-parse --absolute-git-dir 2>/dev/null || true)"
  if [ -n "$gitdir" ] && [ -d "$gitdir" ]; then
    record="$gitdir/$FAMILY_RECORD_NAME"
    # Only a regular file that is not a symlink is read; anything else is
    # neither read nor written (see below).
    if [ -f "$record" ] && [ ! -L "$record" ]; then
      v="$(pool_trim "$(cat "$record" 2>/dev/null || true)")"
      if pool_component_ok "$v"; then echo "$v"; return; fi
      [ -n "$v" ] && pool_family_reject "$v" "$record"
    fi
  fi
  local branch fam=""
  branch="$(git -C "$wt" rev-parse --abbrev-ref HEAD 2>/dev/null || echo)"
  if [ -n "$branch" ] && [ "$branch" != "HEAD" ]; then
    case "$branch" in
      feat/*|feature/*|fix/*|chore/*) branch="${branch#*/}" ;;
      worktree-*) branch="${branch#worktree-}" ;;
    esac
    fam="$(echo "${branch%%[-/]*}" | tr '[:upper:]' '[:lower:]')"
    if pool_component_ok "$fam"; then
      # Best effort, and never through an existing entry: an existing record
      # (an invalid one, a symlink, a fifo, a directory) is left alone, and
      # noclobber creates the file with O_EXCL. An unwritable git dir derives
      # every time.
      if [ -n "$record" ] && [ ! -e "$record" ] && [ ! -L "$record" ]; then
        { ( set -C; printf '%s\n' "$fam" > "$record" ); } 2>/dev/null || true
      fi
      echo "$fam"; return
    fi
    [ -n "$fam" ] && pool_family_reject "$fam" "branch $branch"
  fi
  # Detached head, or a branch that yields no valid family: the worktree's
  # sanitized directory name, which writes no record.
  v="$(basename "$wt" | tr '[:upper:]' '[:lower:]' | tr -c 'a-z0-9-' '-' | sed 's/-*$//')"
  if pool_component_ok "$v"; then echo "$v"; else echo unknown; fi
}

# Convert workspace-relative path "elohim/elohim-storage" → "elohim__elohim-storage"
flatten_path() {
  echo "$1" | tr '/' '_' | sed 's/__*/__/g' | sed 's/^_*//' | sed 's/_*$//'
}

# Slot path: $POOL_ROOT/family/<family>/<flat-ws-rel>/<profile>/
# Containment: each of the three is one valid path component, so the result is
# always exactly three levels under $POOL_ROOT/family. Otherwise nothing is
# printed and the call fails (a `set -e` caller stops rather than building
# outside the pool).
slot_path() {
  local family="$1" ws_rel="$2" profile="${3:-dev}"
  local flat; flat="$(flatten_path "$ws_rel")"
  local part
  for part in "$family" "$flat" "$profile"; do
    if ! pool_component_ok "$part"; then
      printf 'cargo-pool: refusing slot outside the pool: %q is not one path component\n' "$part" >&2
      return 1
    fi
  done
  echo "$POOL_ROOT/family/$family/$flat/$profile"
}

# Gate-runner's linked-worktree rule, shared by manual cargo and agent tools:
# the main checkout keeps the base slot, while a linked worktree appends
# `-wt-<basename(root)>`. Comparing the absolute git-dir and common-dir is the
# same predicate used by worktreeTargetDir in genesis/orchestrator/gate-runner.mjs.
worktree_is_linked() {
  local wt="$1" git_dir common_dir
  git_dir="$(git -C "$wt" rev-parse --path-format=absolute --git-dir 2>/dev/null)" || return 1
  common_dir="$(git -C "$wt" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || return 1
  [ -n "$git_dir" ] && [ -n "$common_dir" ] && [ "$git_dir" != "$common_dir" ]
}

worktree_slot_path() {
  local family="$1" ws_rel="$2" profile="${3:-dev}" wt="$4" base
  base="$(slot_path "$family" "$ws_rel" "$profile")" || return 1
  if worktree_is_linked "$wt"; then
    printf '%s-wt-%s\n' "$base" "$(basename "$wt")"
  else
    printf '%s\n' "$base"
  fi
}

worktree_slot_rule() {
  local wt="$1"
  if worktree_is_linked "$wt"; then
    printf 'linked-worktree suffix=-wt-%s\n' "$(basename "$wt")"
  else
    printf 'main-checkout suffix=none\n'
  fi
}

# Native cargo workspaces in this repo whose target/ should land in the pool.
# WASM/DNA workspaces are excluded by design (hc dna pack canonicalizes
# ./target — moving it breaks the build).
NATIVE_WORKSPACES=(
  "elohim/elohim-storage"
  "doorway/doorway-service"
  "steward/node"
  "elohim/holochain/tests/sweettest"
  "elohim/holochain/tools/hc-dbtool"
  "crates"
)

# Classify a worktree's branch: cleaned | cleaned-dirty | orphan | active |
#                                unknown | broken | missing
classify_worktree() {
  local wt="$1" branch="$2"
  if [ -z "$wt" ] || ! [ -d "$wt" ]; then echo missing; return; fi
  if ! git -C "$wt" rev-parse HEAD >/dev/null 2>&1; then echo broken; return; fi
  if [ -z "$branch" ]; then echo unknown; return; fi
  if ! [ -d "$POOL_PARENT_REPO" ]; then echo unknown; return; fi

  # Merged into dev?
  local merged
  if merged="$(git -C "$POOL_PARENT_REPO" branch --merged dev 2>/dev/null)"; then
    # `git branch --merged` uses `* ` for current, `+ ` for checked-out-elsewhere,
    # `  ` for others. Strip them all.
    if echo "$merged" | sed -E 's/^[*+ ]+ ?//' | grep -Fxq "$branch"; then
      local dirty
      dirty="$(git -C "$wt" status --porcelain 2>/dev/null | head -1)"
      if [ -n "$dirty" ]; then echo cleaned-dirty; else echo cleaned; fi
      return
    fi
  fi

  # Exists on origin?
  if git -C "$POOL_PARENT_REPO" ls-remote --heads origin "$branch" 2>/dev/null \
      | grep -q "refs/heads/$branch"; then
    echo active
  else
    # Branch is NOT merged AND we don't see it on origin. We cannot
    # distinguish "deleted upstream" (true orphan) from "never pushed,
    # still being worked on locally" without external signal. Conservative
    # default: classify as unknown and leave the worktree alone.
    echo unknown
  fi
}

# Steward one worktree: classify, act, log.
# Output format on stdout: tab-separated record per worktree acted on.
#   <classification> <action> <worktree_path> <branch>
# Action is one of: removed | orphan_logged | left
# In dry_run mode, no filesystem mutations — just print the planned action.
#
# Active-subagent override: any worktree with a live process whose CWD is
# inside the worktree path is left untouched regardless of git state. This
# closes the race where a just-dispatched agent (zero commits ahead, no dirty
# files yet) was misclassified as `cleaned` and removed mid-launch.
steward_worktree() {
  local wt="$1" dry_run="${2:-0}"
  local branch
  branch="$(git -C "$wt" rev-parse --abbrev-ref HEAD 2>/dev/null || echo)"

  # Activity check first — overrides everything else.
  local active_pids
  active_pids="$(find_active_subagent_pids "$wt" 2>/dev/null | head -3 | tr '\n' ',' | sed 's/,$//')"
  if [ -n "$active_pids" ]; then
    local ctx; ctx="pids=$active_pids"
    if [ "$dry_run" != "1" ]; then
      log_steward_event "active-subagent" "left" "$wt" "$branch" "$ctx"
    fi
    printf '%s\t%s\t%s\t%s\n' "active-subagent" "left" "$wt" "$branch"
    return
  fi

  local cls action
  cls="$(classify_worktree "$wt" "$branch")"

  case "$cls" in
    cleaned)        action="removed" ;;
    cleaned-dirty)  action="orphan_logged" ;;
    active|unknown|broken|missing) action="left" ;;
    *)              action="left" ;;
  esac

  local archive_ctx=""
  if [ "$dry_run" != "1" ] && [ "$action" = "removed" ]; then
    if pool_store_held "$wt" || pool_records_held "$wt"; then
      # Its flow store and record folders are archived before anything is deleted (design §7.1).
      pool_archive_and_remove "$wt"
      action="$POOL_ARCHIVE_ACTION" archive_ctx="$POOL_ARCHIVE_CTX"
    else
      git -C "$POOL_PARENT_REPO" worktree remove --force "$wt" >/dev/null 2>&1 || action="left"
    fi
  fi
  if [ "$dry_run" != "1" ] && [ "$action" = "orphan_logged" ]; then
    # Dedupe: only append if (wt, branch, cls) isn't already logged. The same
    # merged-dirty worktrees re-trigger on every preflight; without this the
    # log bloats by 3 lines/preflight × ~50 preflights/day. Operator-readable
    # signal beats append-only purity here.
    if ! awk -F'\t' -v wt="$wt" -v br="$branch" -v cls="$cls" \
        '$2==wt && $3==br && $4==cls {exit 0} END {exit 1}' \
        "$(pool_orphan_log)" 2>/dev/null; then
      printf '%s\t%s\t%s\t%s\n' "$(now_iso)" "$wt" "$branch" "$cls" >> "$(pool_orphan_log)"
    fi
  fi
  if [ "$dry_run" != "1" ]; then
    log_steward_event "$cls" "$action" "$wt" "$branch" "$archive_ctx"
  fi
  [ -z "$archive_ctx" ] || printf 'cargo-pool: %s: %s\n' "$wt" "$archive_ctx" >&2

  printf '%s\t%s\t%s\t%s\n' "$cls" "$action" "$wt" "$branch"
}

# ── Archiving a worktree's flow store at removal (station-identity design §7.1) ──
# A worktree's `.eprfs/status/` is its own flow ledger: claims, fulfilments and verdicts made there.
# Removal archives it into the main checkout's `.eprfs/status/retired/<worktree>-<time>/`, where
# `epr flow context` reads it with its provenance; nothing in an archive is rewritten or merged.
# Nothing that may hold a record is ever force-deleted. The main checkout is resolved once, before
# anything moves, from the worktree's own common git directory, and steps 2 to 4 use it. The steps,
# each refusing to go on after a failure:
#   0. every non-empty record folder (POOL_RECORD_DIRS) is copied into the archive's `kept/`, under
#      the same relative path; if the copy fails nothing has changed and the worktree is left;
#   1. the worktree is renamed to a tombstone beside it (`.<name>.tombstone-<time>`), so its path no
#      longer exists; if this fails nothing has changed and the worktree is left in place;
#   2. the tombstone's `.eprfs/status/` is renamed, in one atomic rename on one filesystem, into
#      the archive (a batch already holding a file open appends into the archive); a worktree with
#      record folders but no store gets an archive holding only `kept/`;
#   3. the report and evidence files the store's records name are copied from the tombstone into
#      the archive's `files/`, under the same relative paths;
#   4. the tombstone is deleted and `git worktree prune` drops the registration.
# A failure after step 1 keeps the tombstone and reports it, on this pass and every later one; a
# tombstone is never a usable checkout. Step 5 is pool_archive_orphan_stores, run on every pass.
# A worktree removed any other way (a hand-run `brit worktree remove`) loses its store as before.

# A directory holding its own flow store: a real `.eprfs/status/` directory, not a link to another.
pool_store_held() {
  [ -d "$1/.eprfs/status" ] && ! [ -L "$1/.eprfs" ] && ! [ -L "$1/.eprfs/status" ]
}

# Ignored folders that hold campaign records and durable receipts (the homes CLAUDE.md names for
# work that must survive: `genesis/local-dev/<campaign>/` and any other `local-dev/`, and
# `genesis/a2o/reports/`). Removal copies each non-empty one into the archive's `kept/` first. A
# `**/` entry matches that folder name at any depth; any other entry is a path from the worktree's
# top. This list is the only place these folders are named.
POOL_RECORD_DIRS=('**/local-dev' 'genesis/a2o/reports')

# The record folders under a worktree, as relative paths, outermost only, and only those holding
# something git ignores (a wholly tracked folder, such as `scripts/local-dev/`, is in history).
pool_record_dirs() {
  local wt="$1" entry
  {
    for entry in "${POOL_RECORD_DIRS[@]}"; do
      case "$entry" in
        '**/'*)
          (cd -- "$wt" 2>/dev/null && find . -mindepth 1 \( -name .git -o -name .eprfs -o -name node_modules \
              -o -name target -o -name .cargo-pool -o -path ./.claude/worktrees -o -path ./.worktrees \) -prune \
              -o -type d -name "${entry#\*\*/}" -print 2>/dev/null) | sed 's#^\./##' ;;
        *) [ -d "$wt/$entry" ] && ! [ -L "$wt/$entry" ] && printf '%s\n' "$entry" ;;
      esac
    done
  } | LC_ALL=C sort -u | awk '{ if (kept != "" && index($0, kept "/") == 1) next; print; kept = $0 }' |
    while IFS= read -r entry; do
      [ -n "$(git -C "$wt" ls-files --others --ignored --exclude-standard --directory -- "$entry" 2>/dev/null | head -1)" ] &&
        printf '%s\n' "$entry"
    done
}

pool_records_held() { [ -n "$(pool_record_dirs "$1" | head -1)" ]; }

# Step 0: copy every record folder of <wt> into <staging>/<relative path> with `cp -a`. Sets
# POOL_KEEP_COUNT; returns 1 on the first failed copy (the caller removes the partial staging).
pool_keep_records() {
  local wt="$1" staging="$2" rel n=0
  POOL_KEEP_COUNT=0
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    mkdir -p -- "$staging/$rel" 2>/dev/null || return 1
    cp -a -- "$wt/$rel/." "$staging/$rel/" 2>/dev/null || return 1
    n=$((n + 1))
  done < <(pool_record_dirs "$wt")
  POOL_KEEP_COUNT=$n
}

# The main checkout of the repository <dir> belongs to: the directory holding its common git
# directory, read from <dir> itself. Fails, printing nothing, when that cannot be resolved; it never
# falls back to <dir>.
pool_main_checkout_of() {
  local common
  common="$(git -C "$1" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || return 1
  [ "${common##*/}" = ".git" ] && [ -d "${common%/.git}" ] || return 1
  (cd -P -- "${common%/.git}" 2>/dev/null && pwd -P)
}

# The parent repository's main checkout.
pool_main_checkout() { pool_main_checkout_of "$POOL_PARENT_REPO"; }

# How a repository (default: the parent repository) registers a directory: `registered`,
# `locked` or `none`. An unreadable worktree list reads as `none`.
pool_worktree_registration() {
  local want real path state=none line repo="${2:-$POOL_PARENT_REPO}"
  want="$(cd -P -- "$1" 2>/dev/null && pwd -P)" || { echo none; return; }
  while IFS= read -r line; do
    case "$line" in
      "worktree "*)
        path="${line#worktree }"
        real="$(cd -P -- "$path" 2>/dev/null && pwd -P)" || real="$path"
        if [ "$real" = "$want" ]; then state=registered; else state=none; fi ;;
      locked|"locked "*) [ "$state" = registered ] && { echo locked; return; } ;;
      "") [ "$state" = registered ] && { echo registered; return; } ;;
    esac
  done < <(git -C "$repo" worktree list --porcelain 2>/dev/null; echo)
  echo none
}

# One rename(2): `mv -n -T` within one filesystem, refused if the target exists. Tests override it.
pool_rename() {
  local src="$1" dst="$2"
  { [ -e "$dst" ] || [ -L "$dst" ]; } && return 1
  [ "$(stat -c %d -- "$src" 2>/dev/null)" = "$(stat -c %d -- "$(dirname -- "$dst")" 2>/dev/null)" ] || return 1
  mv -n -T -- "$src" "$dst" 2>/dev/null || return 1
  ! [ -e "$src" ] && ! [ -L "$src" ] && [ -e "$dst" ]
}

pool_stamp() { date -u +%Y%m%dT%H%M%SZ; }

# The archive path for <name> under <main>'s `.eprfs/status/retired/`, unused (and with no staging
# beside it). Sets POOL_ARCHIVE_NEXT, or POOL_ARCHIVE_ERR and returns 1.
pool_archive_dest() {
  local main="$1" name="$2" retired dest n=0 stamp
  POOL_ARCHIVE_ERR="" POOL_ARCHIVE_NEXT=""
  retired="$main/.eprfs/status/retired"
  if ! mkdir -p -- "$retired" 2>/dev/null; then
    POOL_ARCHIVE_ERR="the archive directory $retired cannot be created"
    return 1
  fi
  stamp="$(pool_stamp)"
  dest="$retired/$name-$stamp"
  while [ -e "$dest" ] || [ -L "$dest" ] || [ -e "$dest.kept-staging" ]; do
    n=$((n + 1)); dest="$retired/$name-$stamp-$n"
  done
  POOL_ARCHIVE_NEXT="$dest"
}

# Step 2: rename <holder>/.eprfs/status, in one rename, to <dest>. Sets POOL_ARCHIVE_DEST, or
# POOL_ARCHIVE_ERR and returns 1.
pool_archive_store() {
  local holder="$1" dest="$2"
  POOL_ARCHIVE_DEST="" POOL_ARCHIVE_ERR=""
  if ! pool_rename "$holder/.eprfs/status" "$dest"; then
    POOL_ARCHIVE_ERR="the store $holder/.eprfs/status could not be renamed to $dest in one rename (another filesystem, or the rename failed)"
    return 1
  fi
  POOL_ARCHIVE_DEST="$dest"
}

# Step 3: copy into <archive>/files/ the files the archived store's records name, read from
# <tree>: every `report-path:` slot by its path, and every `evidence:` and `report-cid:` CID by a
# file in <tree> whose canonical body has that CID (flow/mod.rs `body_cid`; a fulfilment records
# its report only by that CID). Prints `copied=<n> not-found=<m>`; exits non-zero on a copy error.
# A torn or unreadable row is skipped, never decoded in part.
pool_archive_files() {
  python3 - "$1" "$2" <<'PY'
import base64, hashlib, json, os, shutil, sys

tree, archive = sys.argv[1], sys.argv[2]
SKIP_DIRS = {'.git', '.eprfs', 'node_modules', 'target', '.cargo-pool', 'dist', '.angular', '.pnpm-store', '.cache'}
SUFFIXES = ('.md', '.json', '.txt', '.yaml', '.yml')
MAX_BYTES = 2 * 1024 * 1024


def rust_lines(text):
    parts = text.split('\n')
    if parts and parts[-1] == '':
        parts.pop()
    return [p[:-1] if p.endswith('\r') else p for p in parts]


def body_cid(text):
    # flow/mod.rs canonical_body: frontmatter stripped when the first line is `---`, then trimmed.
    lines, body = rust_lines(text), text
    if lines and lines[0].strip() == '---':
        for i in range(1, len(lines)):
            if lines[i].strip() == '---':
                body = '\n'.join(lines[i + 1:])
                break
    digest = hashlib.sha256(body.strip().encode('utf-8')).digest()
    return 'b' + base64.b32encode(bytes([0x01, 0x55, 0x12, 0x20]) + digest).decode('ascii').lower().rstrip('=')


paths, cids = set(), set()
try:
    data = open(os.path.join(archive, 'flows.jsonl'), 'rb').read()
except FileNotFoundError:
    data = b''
for raw in data.split(b'\n'):
    try:
        record = json.loads(raw.decode('utf-8')).get('record')
    except Exception:
        continue
    if not isinstance(record, dict) or record.get('kind') != 'event':
        continue
    for slot in record.get('classifiedAs') or []:
        if not isinstance(slot, str):
            continue
        if slot.startswith('report-path:'):
            paths.add(slot[len('report-path:'):])
        elif slot.startswith('evidence:') or slot.startswith('report-cid:'):
            cids.add(slot.split(':', 1)[1])

copied = 0


def copy(rel):
    global copied
    dest = os.path.join(archive, 'files', rel)
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    shutil.copy2(os.path.join(tree, rel), dest)
    copied += 1


def readable(rel):
    full = os.path.join(tree, rel)
    return os.path.isfile(full) and not os.path.islink(full)


wanted = set(cids)
for rel in sorted(paths):
    parts = rel.split('/')
    if not rel or rel.startswith('/') or '..' in parts or not readable(rel):
        continue
    copy(rel)
    try:
        wanted.discard(body_cid(open(os.path.join(tree, rel), encoding='utf-8').read()))
    except (OSError, UnicodeDecodeError):
        pass
if wanted:
    for top, dirs, files in os.walk(tree):
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS and not os.path.islink(os.path.join(top, d))]
        for name in files:
            if not name.endswith(SUFFIXES):
                continue
            full = os.path.join(top, name)
            try:
                if os.path.islink(full) or os.path.getsize(full) > MAX_BYTES:
                    continue
                cid = body_cid(open(full, encoding='utf-8').read())
            except (OSError, UnicodeDecodeError):
                continue
            if cid in wanted:
                wanted.discard(cid)
                copy(os.path.relpath(full, tree))
        if not wanted:
            break
print(f'copied={copied} not-found={len(wanted) + sum(1 for p in paths if not readable(p))}')
PY
}

# Steps 0 to 4 for one registered worktree that holds a store or record folders. <main> is the main
# checkout, resolved before anything moves; when not given it is read from the worktree's own
# common git directory. Sets POOL_ARCHIVE_ACTION (removed | left | tombstone), POOL_ARCHIVE_CTX
# (what happened) and, once removed, POOL_ARCHIVE_DEST.
pool_archive_and_remove() {
  local wt="$1" main="${2:-}" name real tomb n=0 stamp registration copied="no store" dest staging
  name="$(basename -- "$wt")"
  POOL_ARCHIVE_ACTION=left POOL_ARCHIVE_CTX="" POOL_ARCHIVE_DEST=""
  real="$(cd -P -- "$wt" 2>/dev/null && pwd -P)" || {
    POOL_ARCHIVE_CTX="not archived: the worktree cannot be resolved, so it is left in place"; return 0; }
  if [ -z "$main" ] && ! main="$(pool_main_checkout_of "$real")"; then
    POOL_ARCHIVE_CTX="not archived: the main checkout cannot be resolved from the worktree's git directory, so it is left in place"
    return 0
  fi
  if [ "$main" = "$real" ]; then
    POOL_ARCHIVE_CTX="not archived: the main checkout resolves to the worktree itself, so it is left in place"
    return 0
  fi
  registration="$(pool_worktree_registration "$real" "$main")"
  if [ "$registration" != registered ]; then
    POOL_ARCHIVE_CTX="not archived: the worktree is $([ "$registration" = locked ] && echo locked || echo 'not registered'), so it is left in place"
    return 0
  fi
  if ! pool_archive_dest "$main" "$name"; then
    POOL_ARCHIVE_CTX="not archived: $POOL_ARCHIVE_ERR; the worktree is left in place"
    return 0
  fi
  dest="$POOL_ARCHIVE_NEXT"
  staging="$dest.kept-staging"
  if ! pool_keep_records "$wt" "$staging"; then
    rm -rf -- "$staging" 2>/dev/null
    POOL_ARCHIVE_CTX="step 0: copying the record folders into kept/ failed; nothing changed and the worktree is left in place"
    return 0
  fi
  stamp="$(pool_stamp)"
  tomb="$(dirname -- "$wt")/.$name.tombstone-$stamp"
  while [ -e "$tomb" ] || [ -L "$tomb" ]; do n=$((n + 1)); tomb="$(dirname -- "$wt")/.$name.tombstone-$stamp-$n"; done
  if ! pool_rename "$wt" "$tomb"; then
    rm -rf -- "$staging" 2>/dev/null
    POOL_ARCHIVE_CTX="step 1: the worktree could not be renamed to a tombstone; nothing changed and it is left in place"
    return 0
  fi
  POOL_ARCHIVE_ACTION=tombstone
  if pool_store_held "$tomb"; then
    if ! pool_archive_store "$tomb" "$dest"; then
      rm -rf -- "$staging" 2>/dev/null
      POOL_ARCHIVE_CTX="step 2: $POOL_ARCHIVE_ERR; the tombstone $tomb is kept whole"
      return 0
    fi
  elif ! mkdir -- "$dest" 2>/dev/null; then
    rm -rf -- "$staging" 2>/dev/null
    POOL_ARCHIVE_CTX="step 2: the archive $dest cannot be created; the tombstone $tomb is kept whole"
    return 0
  fi
  if [ -d "$staging" ] && ! pool_rename "$staging" "$dest/kept"; then
    POOL_ARCHIVE_CTX="step 2: the kept record folders could not be moved into $dest/kept (they are at $staging); the tombstone $tomb is kept"
    return 0
  fi
  if [ -f "$dest/flows.jsonl" ] && ! copied="$(pool_archive_files "$tomb" "$dest" 2>&1)"; then
    POOL_ARCHIVE_CTX="step 3: copying the named files failed (${copied##*$'\n'}); the store is archived at $dest and the tombstone $tomb is kept"
    return 0
  fi
  if ! rm -rf -- "$tomb" 2>/dev/null; then
    POOL_ARCHIVE_CTX="step 4: the tombstone $tomb could not be deleted; the store is archived at $dest"
    return 0
  fi
  git -C "$main" worktree prune >/dev/null 2>&1 || true
  POOL_ARCHIVE_ACTION=removed POOL_ARCHIVE_DEST="$dest"
  POOL_ARCHIVE_CTX="archived at $dest (${copied}; kept ${POOL_KEEP_COUNT} record folder(s))"
}

# Step 5, every pass: archive the store of any directory under the pool's worktree directory that no
# repository registers as a worktree and that has no `.git` entry at all (an orphan a late batch
# recreated at a removed worktree's path), and name every tombstone a failed pass kept. When the
# worktree list cannot be read (git refuses the repository as dubious ownership after a workspace
# restart, and every live worktree would read as unregistered), the pass is skipped with one line.
pool_archive_orphan_stores() {
  local dry_run="${1:-0}" dir listing main
  [ -d "$POOL_WORKTREES_DIR" ] || return 0
  for dir in "$POOL_WORKTREES_DIR"/.*.tombstone-*; do
    [ -d "$dir" ] || continue
    printf '%s\t%s\t%s\t%s\n' "tombstone" "left" "$dir" "-"
  done
  if ! listing="$(git -C "$POOL_PARENT_REPO" worktree list --porcelain 2>/dev/null)" || [ -z "$listing" ]; then
    printf '%s\t%s\t%s\t%s\n' "orphan-store" "skipped" "$POOL_WORKTREES_DIR" \
      "the worktree list of $POOL_PARENT_REPO cannot be read (dubious ownership after a restart?), so no directory is judged unregistered"
    return 0
  fi
  if ! main="$(pool_main_checkout)"; then
    printf '%s\t%s\t%s\t%s\n' "orphan-store" "skipped" "$POOL_WORKTREES_DIR" "the main checkout cannot be resolved"
    return 0
  fi
  for dir in "$POOL_WORKTREES_DIR"/*; do
    [ -d "$dir" ] && ! [ -L "$dir" ] || continue
    pool_store_held "$dir" || continue
    [ "$(pool_worktree_registration "$dir")" = none ] || continue
    if [ -e "$dir/.git" ] || [ -L "$dir/.git" ]; then
      printf '%s\t%s\t%s\t%s\n' "orphan-store" "left" "$dir" "it has a .git entry"
      continue
    fi
    if [ "$dry_run" = "1" ]; then
      printf '%s\t%s\t%s\t%s\n' "orphan-store" "would-archive" "$dir" "-"
      continue
    fi
    if pool_archive_dest "$main" "$(basename -- "$dir")" && pool_archive_store "$dir" "$POOL_ARCHIVE_NEXT"; then
      log_steward_event "orphan-store" "archived" "$dir" "" "$POOL_ARCHIVE_DEST"
      printf '%s\t%s\t%s\t%s\n' "orphan-store" "archived" "$dir" "$POOL_ARCHIVE_DEST"
    else
      log_steward_event "orphan-store" "left" "$dir" "" "$POOL_ARCHIVE_ERR"
      printf '%s\t%s\t%s\t%s\n' "orphan-store" "left" "$dir" "$POOL_ARCHIVE_ERR"
    fi
  done
}

# Walk every worktree in $POOL_WORKTREES_DIR and steward.
steward_all_worktrees() {
  local dry_run="${1:-0}"
  local wt
  if [ -d "$POOL_WORKTREES_DIR" ]; then
    for wt in "$POOL_WORKTREES_DIR"/*; do
      [ -d "$wt" ] || continue
      steward_worktree "$wt" "$dry_run"
    done
  fi
  pool_archive_orphan_stores "$dry_run"
  steward_gone_worktree_slots "$dry_run"
}

# A suffixed pool profile belongs to the linked worktree named after `-wt-`.
# Once no registered worktree has that basename, the slot is reclaimable. A
# live cargo lock or executable still wins: stale registration never proves
# that a running build is safe to interrupt.
steward_gone_worktree_slots() {
  local dry_run="${1:-0}" live_names="" path name fam slot action gate_fd
  live_names="$(git -C "$POOL_PARENT_REPO" worktree list --porcelain 2>/dev/null \
    | sed -n 's/^worktree //p' \
    | while IFS= read -r path; do basename "$path"; done)" || return 0
  for fam in $(list_families); do
    while IFS= read -r slot; do
      case "${slot##*/}" in
        dev-wt-*) name="${slot##*/dev-wt-}" ;;
        release-wt-*) name="${slot##*/release-wt-}" ;;
        lsp-wt-*) name="${slot##*/lsp-wt-}" ;;
        *) continue ;;
      esac
      [ -n "$name" ] || continue
      if printf '%s\n' "$live_names" | grep -Fxq -- "$name"; then
        continue
      fi
      if [ -L "$slot" ]; then
        printf '%s\t%s\t%s\t%s\n' "stale-worktree-slot" "left-linked" "$slot" "$name"
        continue
      fi
      if slot_pinned "$slot"; then
        printf '%s\t%s\t%s\t%s\n' "stale-worktree-slot" "left-pinned" "$slot" "$name"
        continue
      fi
      if slot_in_use "$slot" || slot_target_busy "$slot"; then
        printf '%s\t%s\t%s\t%s\n' "stale-worktree-slot" "left-busy" "$slot" "$name"
        continue
      fi
      action=reclaimable
      if [ "$dry_run" = "1" ]; then
        if slot_gate_locked "$slot"; then action=left-busy; fi
      elif ! slot_gate_lock_acquire "$slot" gate_fd; then
        action=left-busy
      else
        # The same stable lock the gate tap uses stays held until rm has returned. Recheck the
        # non-gate guards after admission, because their probes are not serialized by this lock.
        if slot_in_use "$slot" || slot_target_busy "$slot"; then
          action=left-busy
        elif rm -rf -- "$slot"; then
          action=removed
        else
          action=left
        fi
        slot_gate_lock_release "$gate_fd"
      fi
      printf '%s\t%s\t%s\t%s\n' "stale-worktree-slot" "$action" "$slot" "$name"
    done < <(list_slots_for_family "$fam")
  done
}

# Append one JSON line to the steward event log. Optional 5th arg is a free-form
# context string folded into the record under "context".
log_steward_event() {
  local cls="$1" action="$2" wt="$3" branch="$4" ctx="${5:-}"
  local line
  line="$(jq -nc \
    --arg ts "$(now_iso)" --arg event steward_clean \
    --arg cls "$cls" --arg action "$action" \
    --arg wt "$wt" --arg branch "$branch" --arg ctx "$ctx" \
    '{ts:$ts,event:$event,classification:$cls,action:$action,worktree_path:$wt,branch:$branch} as $b
     | if ($ctx | length) > 0 then $b + {context:$ctx} else $b end')"
  echo "$line" >> "$(pool_steward_log)" 2>/dev/null || true
}

# Compute disk usage of a directory in bytes (du -sb), or 0 if missing.
# Dereference symlinks so /tmp-backed slots remain visible to pool accounting.
dir_disk_bytes() {
  local d="$1"
  [ -d "$d" ] || { echo 0; return; }
  du -sbL "$d" 2>/dev/null | awk '{print $1}'
}

# Total pool disk usage in bytes.
pool_disk_bytes() {
  dir_disk_bytes "$POOL_ROOT"
}

# Bytes → human-readable.
human_bytes() {
  local b="${1:-0}"
  if [ "$b" -ge 1073741824 ]; then
    awk -v b="$b" 'BEGIN{printf "%.1fG", b/1073741824}'
  elif [ "$b" -ge 1048576 ]; then
    awk -v b="$b" 'BEGIN{printf "%.1fM", b/1048576}'
  elif [ "$b" -ge 1024 ]; then
    awk -v b="$b" 'BEGIN{printf "%.1fK", b/1024}'
  else
    echo "${b}B"
  fi
}

# List active families (subdirs of $POOL_ROOT/family).
list_families() {
  local fr="$POOL_ROOT/family"
  [ -d "$fr" ] || return 0
  find "$fr" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' 2>/dev/null | sort
}

# For one family, list slot paths (3rd level under family/<family>/<ws>/<profile>).
list_slots_for_family() {
  local family="$1"
  local fd="$POOL_ROOT/family/$family"
  [ -d "$fd" ] || return 0
  find "$fd" -mindepth 2 -maxdepth 2 \( -type d -o -type l \) 2>/dev/null | sort
}

# Linked slots are valid build targets but their backing directories live
# outside POOL_ROOT. Account for and lock-check them, but never select them for
# automatic eviction: removing the link would strand the backing artifacts and
# falsely report reclaimed bytes. Their lifecycle remains an operator decision.
family_has_linked_slots() {
  local family="$1"
  local fd="$POOL_ROOT/family/$family"
  [ -d "$fd" ] || return 1
  find "$fd" -mindepth 2 -maxdepth 2 -type l -print -quit 2>/dev/null | grep -q .
}

# Resolve a symlink target even when one or more path components do not exist.
# `readlink -f` cannot do that, which is precisely the post-/tmp-loss case this
# doctor must diagnose.
resolve_link_target_lexical() {
  local link="$1" raw
  raw="$(readlink -- "$link" 2>/dev/null)" || return 1
  case "$raw" in
    /*) readlink -m -- "$raw" ;;
    *)  readlink -m -- "$(dirname "$link")/$raw" ;;
  esac
}

# A missing path is preparable when its nearest existing ancestor is a
# directory. Existing dangling symlinks and regular-file ancestors are not.
path_is_preparable() {
  local candidate="$1" ancestor="$1" parent
  while [ ! -e "$ancestor" ] && [ ! -L "$ancestor" ]; do
    parent="$(dirname "$ancestor")"
    [ "$parent" = "$ancestor" ] && return 1
    ancestor="$parent"
  done
  [ -d "$ancestor" ] && [ "$candidate" != "$ancestor" ]
}

# List every cargo-target symlink the pool owns or relies on. Pool slots have
# the fixed family/<family>/<workspace>/<profile> shape. In-tree target links
# are scanned in the primary checkout and managed worktrees; directories are
# intentionally excluded because legacy-targets already owns that class.
list_cargo_target_links() {
  local family_root="$POOL_ROOT/family"
  if [ -d "$family_root" ]; then
    find "$family_root" -mindepth 3 -maxdepth 3 -type l \
      -printf 'pool-slot\t%p\n' 2>/dev/null
  fi

  local roots=("$POOL_PARENT_REPO") root wt
  if [ -d "$POOL_WORKTREES_DIR" ]; then
    for wt in "$POOL_WORKTREES_DIR"/*; do
      [ -d "$wt" ] && roots+=("$wt")
    done
  fi
  for root in "${roots[@]}"; do
    [ -d "$root" ] || continue
    if [ "$root" = "$POOL_PARENT_REPO" ]; then
      find "$root" -maxdepth 6 -type l -name target \
        -not -path "*/node_modules/*" \
        -not -path "$POOL_ROOT/*" \
        -not -path "*/.git/*" \
        -not -path "$POOL_WORKTREES_DIR/*" \
        -not -path "*/elohim/holochain/dna/*/target" \
        -printf 'in-tree-target\t%p\n' 2>/dev/null
    else
      find "$root" -maxdepth 6 -type l -name target \
        -not -path "*/node_modules/*" \
        -not -path "$POOL_ROOT/*" \
        -not -path "*/.git/*" \
        -not -path "*/elohim/holochain/dna/*/target" \
        -printf 'in-tree-target\t%p\n' 2>/dev/null
    fi
  done | sort -u
}

# Emit unhealthy cargo-target links as TSV:
#   <class> <state> <link> <raw-target> <resolved-target>
# `dangling` means the target is absent but can be recreated under /tmp.
# `unpreparable` means automatic healing is unsafe or structurally impossible.
list_cargo_target_link_findings() {
  local kind link raw resolved state
  while IFS=$'\t' read -r kind link; do
    [ -L "$link" ] || continue
    [ -d "$link" ] && continue
    raw="$(readlink -- "$link" 2>/dev/null || true)"
    resolved="$(resolve_link_target_lexical "$link" 2>/dev/null || true)"
    state=unpreparable
    case "$resolved" in
      /tmp/*)
        path_is_preparable "$resolved" && state=dangling
        ;;
    esac
    printf '%s\t%s\t%s\t%s\t%s\n' "$kind" "$state" "$link" "$raw" "$resolved"
  done < <(list_cargo_target_links)
}

# Recreate the directory behind one dangling link. Healing is deliberately
# constrained to /tmp: never rewrite the link and never create elsewhere.
heal_cargo_target_link() {
  local link="$1" resolved
  [ -L "$link" ] && [ ! -e "$link" ] || return 0
  resolved="$(resolve_link_target_lexical "$link" 2>/dev/null)" || return 1
  case "$resolved" in
    /tmp/*) ;;
    *) return 1 ;;
  esac
  path_is_preparable "$resolved" || return 1
  mkdir -p -- "$resolved" || return 1
  [ -d "$link" ]
}

# Create the minimal source crate used by the opt-in fingerprint write probe.
# The build target itself lives below each slot and is removed after every
# attempt; the source crate lives in /tmp and is removed by the caller.
create_cargo_target_write_probe_crate() {
  local crate_dir="$1"
  mkdir -p -- "$crate_dir/src" || return 1
  printf '%s\n' \
    '[package]' \
    'name = "cargo-pool-doctor-probe"' \
    'version = "0.0.0"' \
    'edition = "2021"' \
    '' \
    '[lib]' \
    'path = "src/lib.rs"' > "$crate_dir/Cargo.toml"
  printf '%s\n' '#![allow(dead_code)]' 'pub fn probe() {}' > "$crate_dir/src/lib.rs"
}

# Emit one TSV result for a Cargo-semantic write probe:
#   <state> <slot> <detail>
# States: ok | fingerprint-enoent | probe-failed | unavailable.
# This never rewrites a slot. Only the reserved disposable subtarget created by
# this function is removed.
probe_cargo_target_slot() {
  local slot="$1" crate_dir="$2" probe_target output state detail cargo_bin
  case "$slot" in
    "$POOL_ROOT"/family/*) ;;
    *) printf 'unavailable\t%s\toutside pool root\n' "$slot"; return 0 ;;
  esac
  if [ ! -d "$slot" ]; then
    printf 'unavailable\t%s\tslot does not resolve to a directory\n' "$slot"
    return 0
  fi

  probe_target="$slot/.cargo-pool-doctor-probe"
  cargo_bin="${CARGO:-cargo}"
  rm -rf -- "$probe_target"
  if output="$(
    CARGO_TARGET_DIR="$probe_target" \
      CARGO_INCREMENTAL=0 \
      RUSTC_WRAPPER="" \
      RUSTFLAGS="" \
      "$cargo_bin" check --manifest-path "$crate_dir/Cargo.toml" --quiet 2>&1
  )"; then
    state=ok
    detail=""
  # Cargo <1.100: <profile>/.fingerprint/<pkg>-<hash>/; 1.100: <profile>/build/<pkg>/<hash>/fingerprint/.
  elif printf '%s\n' "$output" | grep -qE '(\.fingerprint|/build/[^/]+/[0-9a-f]+/fingerprint)/' \
    && printf '%s\n' "$output" | grep -qE 'No such file or directory|os error 2'; then
    state=fingerprint-enoent
    detail="$(printf '%s\n' "$output" | grep -E '(\.fingerprint|/build/[^/]+/[0-9a-f]+/fingerprint)/' | head -1)"
  else
    state=probe-failed
    detail="$(printf '%s\n' "$output" | head -1)"
  fi
  rm -rf -- "$probe_target"
  detail="${detail//$'\t'/ }"
  printf '%s\t%s\t%s\n' "$state" "$slot" "$detail"
}

# Deterministic backing path for a pool slot converted after a fingerprint
# ENOENT probe. The workspace's existing flat name is intentionally stable
# across invocations; an existing target is a collision and is never reused.
fingerprint_heal_target_for_slot() {
  local slot="$1" rel family rest flat profile
  case "$slot" in
    "$POOL_ROOT"/family/*) rel="${slot#"$POOL_ROOT/family/"}" ;;
    *) return 1 ;;
  esac
  family="${rel%%/*}"
  rest="${rel#*/}"
  flat="${rest%%/*}"
  profile="${rest#*/}"
  [ -n "$family" ] && [ -n "$flat" ] && [ -n "$profile" ] || return 1
  [ "$rest" != "$profile" ] || return 1
  case "$profile" in */*) return 1 ;; esac
  printf '/tmp/pool-%s-target\n' "$flat"
}

# Convert one regular pool slot to its deterministic /tmp-backed symlink.
# The caller must have observed fingerprint-enoent for this exact slot while
# holding the doctor probe lock. Results are returned in the three globals so
# the mutation occurs in the caller shell rather than a command-substitution
# subshell.
#
# heal_fingerprint_enoent_slot <slot> <protected-families> <force:0|1> <apply:0|1>
heal_fingerprint_enoent_slot() {
  local slot="$1" protected=" ${2:-} " force="${3:-0}" apply="${4:-1}"
  local rel family target bytes warm_cost
  FINGERPRINT_HEAL_STATE=failed
  FINGERPRINT_HEAL_TARGET=""
  FINGERPRINT_HEAL_DETAIL=""

  case "$slot" in
    "$POOL_ROOT"/family/*) rel="${slot#"$POOL_ROOT/family/"}" ;;
    *) FINGERPRINT_HEAL_DETAIL="outside pool root"; return 1 ;;
  esac
  family="${rel%%/*}"
  if [ ! -d "$slot" ] || [ -L "$slot" ]; then
    FINGERPRINT_HEAL_DETAIL="slot is not a regular directory"
    return 1
  fi
  target="$(fingerprint_heal_target_for_slot "$slot" 2>/dev/null)" || {
    FINGERPRINT_HEAL_DETAIL="slot does not have family/<family>/<flatname>/<profile> shape"
    return 1
  }
  FINGERPRINT_HEAL_TARGET="$target"

  if [ "$force" != "1" ]; then
    case "$protected" in
      *" $family "*)
        FINGERPRINT_HEAL_STATE=refused
        FINGERPRINT_HEAL_DETAIL="active family '$family' (override with --force)"
        return 1
        ;;
    esac
    if slot_locked "$slot"; then
      FINGERPRINT_HEAL_STATE=refused
      FINGERPRINT_HEAL_DETAIL="slot is flock'd (override with --force)"
      return 1
    fi
  fi
  if [ -e "$target" ] || [ -L "$target" ]; then
    FINGERPRINT_HEAL_STATE=refused
    FINGERPRINT_HEAL_DETAIL="deterministic target already exists; refusing to merge or overwrite it"
    return 1
  fi

  bytes="$(dir_disk_bytes "$slot")"
  warm_cost="$(human_bytes "${bytes:-0}") of warm artifacts; if /tmp reaps the target, the next build is cold"
  if [ "$apply" != "1" ]; then
    FINGERPRINT_HEAL_STATE=would-heal
    FINGERPRINT_HEAL_DETAIL="$warm_cost"
    return 0
  fi

  # Recheck the live lock at the last responsible moment. --force is an
  # explicit operator override for both this guard and active-family guard.
  if [ "$force" != "1" ] && slot_locked "$slot"; then
    FINGERPRINT_HEAL_STATE=refused
    FINGERPRINT_HEAL_DETAIL="slot became flock'd before conversion (override with --force)"
    return 1
  fi
  if ! mv -- "$slot" "$target"; then
    FINGERPRINT_HEAL_DETAIL="could not move slot to deterministic /tmp target"
    return 1
  fi
  if ! ln -s -- "$target" "$slot"; then
    if mv -- "$target" "$slot"; then
      FINGERPRINT_HEAL_DETAIL="could not create symlink; original slot restored"
    else
      FINGERPRINT_HEAL_DETAIL="could not create symlink or restore slot; artifacts remain at $target"
    fi
    return 1
  fi

  FINGERPRINT_HEAL_STATE=healed
  FINGERPRINT_HEAL_DETAIL="$warm_cost"
  return 0
}

# ---------------------------------------------------------------------------
# Disk-pressure probe — substrate-agnostic. Reports on the volume containing
# $POOL_PARENT_REPO. Used by preflight for warn/critical banners. Also used by
# operator's `cargo-pool status`. The same probe will serve a future pnpm
# bloat hook — disk pressure is one signal regardless of source.

# Echo the integer percent-used for the volume containing $1 (default
# POOL_PARENT_REPO). Empty string if df fails.
disk_pct_used() {
  df -P "${1:-$POOL_PARENT_REPO}" 2>/dev/null \
    | awk 'NR==2 {gsub("%","",$5); print $5}'
}

# Echo human-readable "<used> used / <avail> free / <size> total".
disk_human_summary() {
  df -h "${1:-$POOL_PARENT_REPO}" 2>/dev/null \
    | awk 'NR==2 {printf "%s used / %s free / %s total", $3, $4, $2}'
}

# Echo a status keyword (ok | warn | critical) given a percent-used integer.
disk_status_for_pct() {
  local pct="${1:-0}"
  [ -z "$pct" ] && { echo unknown; return; }
  if [ "$pct" -ge 90 ]; then echo critical
  elif [ "$pct" -ge 80 ]; then echo warn
  else echo ok
  fi
}

# ---------------------------------------------------------------------------
# Legacy target-dir sweep — finds target/ dirs that should be in the pool but
# aren't, plus target/ dirs the pool intentionally exempts (WASM/DNA/typesrc)
# so the operator can see the full picture.
#
# Classifies each target/ dir as:
#   native     — under one of NATIVE_WORKSPACES; safe to remove (pool rebuilds)
#   wasm       — under elohim/holochain/dna/* or sibling of dna.yaml/happ.yaml;
#                MUST keep (hc dna pack canonicalizes ./target)
#   typesrc    — under elohim/sdk/domains/*/types/*; tiny TS codegen artifacts;
#                leave alone (rebuilt cheaply, not on the disk-pressure path)
#   unknown    — anything else; report, don't auto-clean
#
# Output format on stdout (tab-separated): <classification> <bytes> <path>
# With a <class>, only that class is measured and listed: measuring is the slow part.
list_legacy_targets() {
  local want="${1:-}" roots=()
  roots+=("$POOL_PARENT_REPO")
  if [ -d "$POOL_WORKTREES_DIR" ]; then
    local wt
    for wt in "$POOL_WORKTREES_DIR"/*; do
      [ -d "$wt" ] && roots+=("$wt")
    done
  fi
  local root
  for root in "${roots[@]}"; do
    find "$root" -maxdepth 6 \
      \( -name node_modules -o -name .git -o -path "$POOL_ROOT" \) -prune -o \
      -type d -name target -print 2>/dev/null
  done | sort -u | while IFS= read -r t; do
    local cls bytes
    cls="$(classify_legacy_target "$t")"
    [ -z "$want" ] || [ "$cls" = "$want" ] || continue
    bytes="$(dir_disk_bytes "$t")"
    printf '%s\t%s\t%s\n' "$cls" "$bytes" "$t"
  done
}

# Classify one target/ dir. See list_legacy_targets for categories.
classify_legacy_target() {
  local t="$1"
  local parent; parent="$(dirname "$t")"
  case "$parent" in
    */elohim/holochain/dna|*/elohim/holochain/dna/*) echo wasm; return ;;
    */elohim/sdk/domains/*/types|*/elohim/sdk/domains/*/types/*) echo typesrc; return ;;
  esac
  # cdylib parent? → WASM workspace.
  if [ -f "$parent/Cargo.toml" ] && grep -qE 'crate-type *= *\[[^]]*"cdylib"' "$parent/Cargo.toml" 2>/dev/null; then
    echo wasm; return
  fi
  # dna.yaml/happ.yaml adjacent? → WASM.
  if [ -f "$parent/dna.yaml" ] || [ -f "$parent/happ.yaml" ]; then
    echo wasm; return
  fi
  # Native workspace match? — parent path ends with one of NATIVE_WORKSPACES.
  local ws
  for ws in "${NATIVE_WORKSPACES[@]}"; do
    case "$parent" in *"/$ws"|*"/$ws/") echo native; return ;; esac
  done
  echo unknown
}

# Total of the bytes column of a listing on stdin.
pool_sum_bytes() { awk -F'\t' '{sum+=$2} END {printf "%.0f\n", sum+0}'; }

# Sum bytes of all "native" legacy targets — i.e. recoverable disk if cleaned.
legacy_native_bytes() { list_legacy_targets native 2>/dev/null | pool_sum_bytes; }

# Remove all `native` legacy target/ dirs (the safe-to-clean class). Echo each
# removal on stdout. Used by `cargo-pool legacy-targets --clean`. A caller that
# already holds a `native` listing passes it as $2, so the tree is walked once.
clean_legacy_native_targets() {
  local dry="${1:-0}" list
  if [ "$#" -ge 2 ]; then list="$2"; else list="$(list_legacy_targets native 2>/dev/null)"; fi
  [ -n "$list" ] || return 0
  printf '%s\n' "$list" \
    | while IFS=$'\t' read -r cls bytes path; do
      if [ "$dry" = "1" ]; then
        printf 'would-remove\t%s\t%s\n' "$(human_bytes "$bytes")" "$path"
      else
        rm -rf "$path" 2>/dev/null && \
          printf 'removed\t%s\t%s\n' "$(human_bytes "$bytes")" "$path"
      fi
    done
}

# ---------------------------------------------------------------------------
# Active-subagent detection — scan /proc/*/cwd for any process whose CWD is
# inside $1 (the worktree path). Echo one PID per line. Empty if none.
#
# Closes the steward-vs-just-dispatched-agent race observed 2026-05-10: a
# wave-2 worktree was classified `cleaned` 60s after creation because it had
# zero commits ahead and no dirty files yet — but an agent's CWD was inside.
find_active_subagent_pids() {
  local wt="$1"
  [ -d "$wt" ] || return 0
  local resolved
  resolved="$(cd "$wt" 2>/dev/null && pwd -P)" || return 0
  local pid_dir pid cwd
  for pid_dir in /proc/[0-9]*; do
    pid="${pid_dir##*/}"
    cwd="$(readlink "$pid_dir/cwd" 2>/dev/null)" || continue
    case "$cwd" in
      "$resolved"|"$resolved"/*) echo "$pid" ;;
    esac
  done
}

# Echo the first arg of /proc/<pid>/cmdline (the executable name), truncated.
proc_cmd_snippet() {
  local pid="$1"
  local raw
  raw="$(tr '\0' ' ' </proc/"$pid"/cmdline 2>/dev/null | head -c 80)"
  echo "${raw:-?}"
}

# ---------------------------------------------------------------------------
# Stale-incremental pruner — Cargo doesn't GC its incremental/ subdirs when
# branches get merged; the per-crate hash dir persists indefinitely with the
# fingerprints of a now-deleted branch's source diff. Slot growth across Wave
# 1→5 was 16G→81G; most was stale incrementals.
#
# Layout under a slot:
#   $slot/{debug,release}/incremental/<crate>-<hash>/
# We prune the per-crate hash dirs whose mtime is older than $days.
# Naive — branch-aware variant deferred.

# Echo tab-separated <bytes> <path> for each stale incremental hash dir.
list_stale_incrementals() {
  local days="${1:-3}"
  [ -d "$POOL_ROOT/family" ] || return 0
  find "$POOL_ROOT/family" -mindepth 6 -maxdepth 6 -type d \
    -path '*/incremental/*' -mtime "+$days" -print 2>/dev/null \
    | while IFS= read -r d; do
      printf '%s\t%s\n' "$(dir_disk_bytes "$d")" "$d"
    done
}

# Total bytes recoverable by pruning stale incrementals older than $days.
stale_incremental_bytes() {
  list_stale_incrementals "${1:-3}" | awk -F'\t' '{sum+=$1} END {print sum+0}'
}

# Prune stale incremental hash dirs older than $days. Dry-run by default;
# pass yes=1 to apply. Echos one line per entry.
prune_stale_incrementals() {
  local days="${1:-3}" yes="${2:-0}"
  list_stale_incrementals "$days" | while IFS=$'\t' read -r bytes path; do
    if [ "$yes" = "1" ]; then
      rm -rf "$path" 2>/dev/null && \
        printf 'removed\t%s\t%s\n' "$(human_bytes "$bytes")" "$path"
    else
      printf 'would-remove\t%s\t%s\n' "$(human_bytes "$bytes")" "$path"
    fi
  done
}

# ---------------------------------------------------------------------------
# Slot watermarks — high-water mark of observed slot size, in bytes. Written
# by pool-postflight on each session Stop, monotonically rises. The estimator
# prefers HWM × safety factor when available; falls back to hardcoded 10G/3G
# when a slot has never been observed.
#
# Why HWM (not average / last): the cost we care about is "will the next
# build fit," which is bounded by peak. The HWM grows as builds get bigger
# (deps added, new workspaces), and survives across `cargo clean` because we
# only ever overwrite with max.

watermark_file() { echo "$1/.peak-size"; }

# Read HWM for a slot path, in bytes. Echo 0 if missing.
read_slot_watermark() {
  local f; f="$(watermark_file "$1")"
  [ -f "$f" ] && cat "$f" 2>/dev/null || echo 0
}

# Record current du into HWM, keeping the maximum. Quiet on no-op.
record_slot_watermark() {
  local slot="$1"
  [ -d "$slot" ] || return 0
  local cur; cur="$(dir_disk_bytes "$slot")"
  [ "${cur:-0}" -eq 0 ] && return 0
  local f; f="$(watermark_file "$slot")"
  local prev; prev="$(read_slot_watermark "$slot")"
  if [ "$cur" -gt "${prev:-0}" ]; then
    echo "$cur" > "$f"
  fi
}

# Walk every slot under POOL_ROOT/family/*/*/{dev,release} and update HWMs.
# Called by pool-postflight.sh on Stop.
record_all_slot_watermarks() {
  [ -d "$POOL_ROOT/family" ] || return 0
  local fam slot
  for fam in $(list_families); do
    while IFS= read -r slot; do
      case "$slot" in
        */dev|*/release|*/dev-wt-*|*/release-wt-*) record_slot_watermark "$slot" ;;
      esac
    done < <(list_slots_for_family "$fam")
  done
}

# Estimate cost in GB for next cargo invocation in a worktree's slot(s).
# Strategy:
#   1. If a slot already exists AND has a HWM file → ceil(HWM × 1.2) / 1G.
#   2. Else if slot exists (warm, no HWM yet) → 3G (hardcoded).
#   3. Else (cold slot) → look for sibling family's HWM for the same workspace
#      as a cross-family reference (most cargo workspaces have similar cost
#      across families). Use that × 1.2 if found.
#   4. Else hardcoded 10G cold.
# Output: single integer GB.
estimate_slot_cost_gb() {
  local wt="$1"
  local family; family="$(detect_family "$wt")"
  local total=0 ws slot bytes
  for ws in "${NATIVE_WORKSPACES[@]}"; do
    [ -d "$wt/$ws" ] || continue
    slot="$(worktree_slot_path "$family" "$ws" dev "$wt")"
    bytes=0
    if [ -d "$slot" ]; then
      bytes="$(read_slot_watermark "$slot")"
      if [ "${bytes:-0}" -eq 0 ]; then bytes=$((3 * 1073741824)); fi
    else
      # Cold slot: try sibling families' HWM for the same workspace.
      local sib_hwm; sib_hwm="$(cross_family_watermark "$ws")"
      if [ "${sib_hwm:-0}" -gt 0 ]; then
        bytes="$sib_hwm"
      else
        bytes=$((10 * 1073741824))
      fi
    fi
    # Apply +20% safety margin and convert to GB ceil.
    local gb=$(( (bytes * 12 / 10 + 1073741823) / 1073741824 ))
    total=$((total + gb))
  done
  echo "$total"
}

# Echo the maximum HWM across all families for a given workspace_rel_path
# (e.g. "elohim/elohim-storage"). Used to seed cold-slot estimates from
# observed peak in any other family. Empty/0 if no observation exists.
cross_family_watermark() {
  local ws="$1"
  local flat; flat="$(flatten_path "$ws")"
  local fr="$POOL_ROOT/family"
  [ -d "$fr" ] || { echo 0; return; }
  local best=0 wm slot
  local fam
  for fam in $(list_families); do
    for slot in "$fr/$fam/$flat"/dev "$fr/$fam/$flat"/dev-wt-*; do
      [ -d "$slot" ] || continue
      wm="$(read_slot_watermark "$slot")"
      if [ "${wm:-0}" -gt "$best" ]; then best="$wm"; fi
    done
  done
  echo "$best"
}

# Disk budget for a worktree — checks free space against estimate × 1.5.
# Echos "<estimate_gb>\t<free_gb>\t<verdict>" where verdict is ok|tight|short.
disk_budget_for_worktree() {
  local wt="$1"
  local est; est="$(estimate_slot_cost_gb "$wt")"
  local free_kb
  free_kb="$(df -P "$POOL_PARENT_REPO" 2>/dev/null | awk 'NR==2 {print $4}')"
  local free_gb=$((${free_kb:-0} / 1024 / 1024))
  local verdict
  local needed=$((est * 3 / 2))
  if [ "$free_gb" -ge "$needed" ]; then
    verdict=ok
  elif [ "$free_gb" -ge "$est" ]; then
    verdict=tight
  else
    verdict=short
  fi
  printf '%s\t%s\t%s\n' "$est" "$free_gb" "$verdict"
}

# Marker file used to detect "worktrees created since last preflight."
pool_last_preflight() { echo "$POOL_ROOT/.last-preflight"; }

# Echo paths of worktrees newer than the last-preflight marker. Empty on
# first run (marker doesn't exist yet — touch is the caller's job).
worktrees_newer_than_marker() {
  local marker; marker="$(pool_last_preflight)"
  [ -d "$POOL_WORKTREES_DIR" ] || return 0
  [ -e "$marker" ] || return 0
  find "$POOL_WORKTREES_DIR" -mindepth 1 -maxdepth 1 -type d \
    -newer "$marker" 2>/dev/null
}

# ---------------------------------------------------------------------------
# JS / Angular cache hygiene — same shape as legacy-targets and stale
# incrementals, applied to node_modules and .angular caches that bloat the
# same /projects volume cargo does. Active-subagent override applies: if a
# process CWD lives inside the containing worktree, the cache is left alone.

# Walk up from $1 to find the nearest dir containing .git (worktree root).
# Echoes the resolved path, or empty if none.
containing_worktree() {
  local d
  d="$(cd "$(dirname "${1}")" 2>/dev/null && pwd -P)" || return 0
  while [ "$d" != "/" ] && [ -n "$d" ]; do
    [ -e "$d/.git" ] && { echo "$d"; return 0; }
    d="$(dirname "$d")"
  done
}

# Is this directory inside an active-subagent's worktree?
in_active_worktree() {
  local target="$1"
  local wt; wt="$(containing_worktree "$target")"
  [ -z "$wt" ] && return 1
  local pids; pids="$(find_active_subagent_pids "$wt" 2>/dev/null | head -1)"
  [ -n "$pids" ]
}

# Tighter scope than in_active_worktree — does any process have CWD in the
# IMMEDIATE parent directory of the target (the "project" scope, not the
# whole repo). Used for node_modules / .angular hygiene: the worktree-wide
# check is too broad in a monorepo, where Claude/IDE/shells routinely sit
# at the repo root and would falsely mark every sub-project node_modules
# as active.
#
# $2 (optional): a pool_cwds reading to judge against, for a caller that asks
# about many trees. One reading per tree was the half hour of backlog row 292.
in_active_project() {
  local project cwd cwds
  project="$(cd "$(dirname "$1")" 2>/dev/null && pwd -P)" || return 1
  if [ "$#" -ge 2 ]; then cwds="$2"; else cwds="$(pool_cwds)"; fi
  while IFS= read -r cwd; do
    case "$cwd" in
      "$project"|"$project"/*) return 0 ;;
    esac
  done <<<"$cwds"
  return 1
}

# The working directory of every process, one per line, each once.
pool_cwds() {
  find /proc -mindepth 2 -maxdepth 2 -path '/proc/[0-9]*/cwd' -printf '%l\n' 2>/dev/null | sort -u
}

# Classify one node_modules dir by freshness against its nearest lockfile.
# Echoes: stale | fresh | active | unknown. $2 (optional): a pool_cwds reading.
classify_node_modules() {
  local nm="$1"
  if in_active_project "$@"; then echo active; return; fi
  local parent; parent="$(dirname "$nm")"
  local lockfile=""
  # Find the nearest lockfile by walking up from $parent.
  local d="$parent"
  while [ "$d" != "/" ] && [ -n "$d" ]; do
    for cand in "$d/pnpm-lock.yaml" "$d/package-lock.json" "$d/yarn.lock"; do
      if [ -f "$cand" ]; then lockfile="$cand"; break 2; fi
    done
    d="$(dirname "$d")"
  done
  if [ -z "$lockfile" ]; then echo unknown; return; fi
  # Stale if lockfile is newer than .modules.yaml (pnpm's done-marker) or the
  # dir itself when no .modules.yaml exists.
  local marker="$nm/.modules.yaml"
  if [ -f "$marker" ]; then
    if [ "$lockfile" -nt "$marker" ]; then echo stale; else echo fresh; fi
  else
    if [ "$lockfile" -nt "$nm" ]; then echo stale; else echo fresh; fi
  fi
}

# List all node_modules outside pool, sophia submodule, and nested under
# other node_modules. Output: <classification>\t<bytes>\t<path>
# The class is read before the size, because measuring a tree is the slow part:
# `stale` measures and lists only the stale trees, `all` every tree that is not
# active, and no argument measures them all.
list_node_modules() {
  local want="${1:-}" roots=() cwds
  roots+=("$POOL_PARENT_REPO")
  if [ -d "$POOL_WORKTREES_DIR" ]; then
    local wt
    for wt in "$POOL_WORKTREES_DIR"/*; do
      [ -d "$wt" ] && roots+=("$wt")
    done
  fi
  local root
  cwds="$(pool_cwds)"
  for root in "${roots[@]}"; do
    find "$root" -maxdepth 6 \
      \( -name .git -o -path "*/sophia" -o -path "$POOL_ROOT" \) -prune -o \
      -type d -name node_modules -print -prune 2>/dev/null
  done | sort -u | while IFS= read -r nm; do
    local cls bytes
    cls="$(classify_node_modules "$nm" "$cwds")"
    case "$want" in
      stale) [ "$cls" = stale ] || continue ;;
      all) [ "$cls" != active ] || continue ;;
    esac
    bytes="$(dir_disk_bytes "$nm")"
    printf '%s\t%s\t%s\n' "$cls" "$bytes" "$nm"
  done
}

# Total bytes recoverable by cleaning stale node_modules (lockfile drift).
node_modules_stale_bytes() { list_node_modules stale 2>/dev/null | pool_sum_bytes; }

# Total bytes across ALL non-active node_modules. Used for "nuke" estimate.
node_modules_nuke_bytes() { list_node_modules all 2>/dev/null | pool_sum_bytes; }

# Clean node_modules. mode=stale (default) → only `stale` class.
#                    mode=all              → everything except `active`.
# A caller that already holds the listing of that mode passes it as $3. Each tree
# is classed again just before it goes: an install or a process may have come
# since the listing.
clean_node_modules() {
  local mode="${1:-stale}" dry="${2:-0}" list
  if [ "$#" -ge 3 ]; then list="$3"; else list="$(list_node_modules "$mode" 2>/dev/null)"; fi
  [ -n "$list" ] || return 0
  printf '%s\n' "$list" \
    | while IFS=$'\t' read -r cls bytes path; do
      cls="$(classify_node_modules "$path")"
      case "$mode:$cls" in stale:stale) ;; stale:*|all:active) continue ;; esac
      if [ "$dry" = "1" ]; then
        printf 'would-remove\t%s\t%s\t%s\n' "$cls" "$(human_bytes "$bytes")" "$path"
      else
        rm -rf "$path" 2>/dev/null && \
          printf 'removed\t%s\t%s\t%s\n' "$cls" "$(human_bytes "$bytes")" "$path"
      fi
    done
}

# .angular cache hygiene — pure speed cache, always safe to delete; Angular
# CLI rebuilds on next start/build. Default age threshold: 7 days.

# List .angular caches with bytes + age-in-days. Output:
#   <age_days>\t<bytes>\t<path>  or  active\t<bytes>\t<path>
list_angular_caches() {
  local roots=()
  roots+=("$POOL_PARENT_REPO")
  if [ -d "$POOL_WORKTREES_DIR" ]; then
    local wt
    for wt in "$POOL_WORKTREES_DIR"/*; do
      [ -d "$wt" ] && roots+=("$wt")
    done
  fi
  local root
  for root in "${roots[@]}"; do
    find "$root" -maxdepth 6 -type d -name .angular \
      -not -path "*/node_modules/*" \
      -not -path "*/sophia/*" \
      -not -path "$POOL_ROOT/*" \
      -not -path "*/.git/*" \
      -print 2>/dev/null
  done | sort -u | while IFS= read -r ac; do
    local bytes age_days mtime now
    bytes="$(dir_disk_bytes "$ac")"
    if in_active_project "$ac"; then
      printf 'active\t%s\t%s\n' "$bytes" "$ac"
      continue
    fi
    mtime="$(stat -c %Y "$ac" 2>/dev/null || echo 0)"
    now="$(date +%s)"
    age_days=$(( (now - mtime) / 86400 ))
    printf '%s\t%s\t%s\n' "$age_days" "$bytes" "$ac"
  done
}

# Total bytes from .angular caches older than $days that are not active.
angular_cache_stale_bytes() {
  local days="${1:-7}"
  list_angular_caches 2>/dev/null \
    | awk -F'\t' -v d="$days" '$1!="active" && ($1+0) >= d {sum+=$2} END {print sum+0}'
}

# All non-active .angular bytes (full nuke estimate).
angular_cache_total_bytes() {
  list_angular_caches 2>/dev/null \
    | awk -F'\t' '$1!="active" {sum+=$2} END {print sum+0}'
}

clean_angular_caches() {
  local days="${1:-7}" dry="${2:-0}"
  list_angular_caches 2>/dev/null \
    | awk -F'\t' -v d="$days" '$1!="active" && ($1+0) >= d' \
    | while IFS=$'\t' read -r age_days bytes path; do
      if [ "$dry" = "1" ]; then
        printf 'would-remove\t%sd\t%s\t%s\n' "$age_days" "$(human_bytes "$bytes")" "$path"
      else
        rm -rf "$path" 2>/dev/null && \
          printf 'removed\t%sd\t%s\t%s\n' "$age_days" "$(human_bytes "$bytes")" "$path"
      fi
    done
}

# ---------------------------------------------------------------------------
# Pool policy (pool-policy.json) — the operator's standing eviction decisions,
# committed to the repo so enforcement is deterministic. See the policy file's
# _comment / _dispositions for semantics. All readers fail-soft to safe
# defaults when the file is missing (e.g. on an old branch).

POOL_POLICY_FILE="${CARGO_TARGET_POOL_POLICY:-$(cd "$(dirname "${BASH_SOURCE[0]}")" 2>/dev/null && pwd)/../pool-policy.json}"

# policy_get <jq-expr> <default> — read one value from the policy file.
policy_get() {
  local expr="$1" default="${2:-}" v=""
  if [ -f "$POOL_POLICY_FILE" ]; then
    v="$(jq -r "$expr // empty" "$POOL_POLICY_FILE" 2>/dev/null)"
  fi
  echo "${v:-$default}"
}

policy_pool_max_gb() { policy_get '.pool_max_gb' 150; }
policy_soft_pct()    { policy_get '.volume_soft_pct' 75; }
policy_hard_pct()    { policy_get '.volume_hard_pct' 85; }
policy_stale_days()  { policy_get '.stale_incremental_days' 3; }
policy_hash_keep()   { policy_get '.artifact_hash_keep' 1; }
policy_hash_min_mb() { policy_get '.artifact_min_mb' 64; }
policy_hash_min_age_hours() { policy_get '.artifact_min_age_hours' 6; }

# Disposition for a family, falling back to the "*" entry, then 'ttl'.
policy_family_disposition() {
  local fam="$1" v
  v="$(policy_get ".families[\"$fam\"].disposition" '')"
  [ -n "$v" ] && { echo "$v"; return; }
  policy_get '.families["*"].disposition' 'ttl'
}

policy_family_ttl_days() {
  local fam="$1" v
  v="$(policy_get ".families[\"$fam\"].ttl_days" '')"
  [ -n "$v" ] && { echo "$v"; return; }
  policy_get '.families["*"].ttl_days' 7
}

policy_family_max_gb() { policy_get ".families[\"$1\"].max_gb" 0; }
policy_keep_warm_slot_days() { policy_get '.keep_warm_slot_days' 7; }

# ---------------------------------------------------------------------------
# Enforce guards — what enforce_pool must never touch.

# A slot is locked when a live cargo holds its advisory .cargo-lock. We test
# with a non-blocking flock attempt: if we CANNOT take the lock, cargo holds
# it. Never kill or starve a running build (see memory:
# feedback_workflow_long_cargo_orphan_lock — orphaned-looking locks resolve
# when the build finishes; the work lands on disk).
slot_locked() {
  local slot="${1:-}" prof lock
  [ -n "$slot" ] || return 1
  for prof in debug release; do
    lock="$slot/$prof/.cargo-lock"
    [ -f "$lock" ] || continue
    if ! flock -n "$lock" true 2>/dev/null; then
      return 0
    fi
  done
  return 1
}

# A slot whose built binary is the running image of a live process (the local
# mesh runs elohim-storage/doorway straight out of their pool slots). A lock
# says "cargo is writing here"; this says "something is executing from here".
# Evicting such a slot would not crash the process (the inode lives until
# close) but it strands the restart path (`hc-mesh.sh storage-restart`
# re-execs the recorded exe), so eviction treats it as in-use.
slot_exec_busy() {
  local slot="${1:-}" pid_dir exe
  [ -n "$slot" ] || return 1
  for pid_dir in /proc/[0-9]*; do
    exe="$(readlink "$pid_dir/exe" 2>/dev/null)" || continue
    case "$exe" in "$slot"/*) return 0 ;; esac
  done
  return 1
}

# A gate serializes the whole recipe, including its post-build tests, with this lock. It is
# separate from Cargo's profile lock and must remain a hard reclamation guard. The lock file is
# beside the slot: reclaim can delete the slot while retaining the exact locked inode until rm ends.
slot_gate_lock_path() {
  local slot="${1:-}"
  [ -n "$slot" ] || return 1
  printf '%s.gate.lock\n' "$slot"
}

slot_gate_locked() {
  local slot="${1:-}" lock
  [ -n "$slot" ] || return 1
  lock="$(slot_gate_lock_path "$slot")" || return 1
  [ -e "$lock" ] || return 1
  ! flock -n "$lock" true 2>/dev/null
}

slot_gate_lock_acquire() {
  local slot="${1:-}" result_var="${2:-}" lock fd
  [ -n "$slot" ] && [ -n "$result_var" ] || return 1
  lock="$(slot_gate_lock_path "$slot")" || return 1
  mkdir -p "$(dirname "$lock")" || return 1
  exec {fd}>>"$lock" || return 1
  if ! flock -n "$fd" 2>/dev/null; then
    exec {fd}>&-
    return 1
  fi
  printf -v "$result_var" '%s' "$fd"
}

slot_gate_lock_release() {
  local fd="${1:-}"
  [ -n "$fd" ] || return 0
  exec {fd}>&-
}

# Delete a whole family without ever unlinking its stable sibling lock inodes. Every slot lock is
# acquired first and held through every rm; one busy slot makes the family eviction a no-op.
delete_family_with_gate_locks() {
  local fam="${1:-}" fd slot gate_fd gate_fds="" slots="" status=0
  [ -n "$fam" ] || return 1
  fd="$POOL_ROOT/family/$fam"
  [ -d "$fd" ] || return 0
  while IFS= read -r slot; do
    [ -n "$slot" ] || continue
    slots="${slots}${slot}
"
    if ! slot_gate_lock_acquire "$slot" gate_fd; then
      while IFS= read -r gate_fd; do slot_gate_lock_release "$gate_fd"; done <<< "$gate_fds"
      return 75
    fi
    gate_fds="${gate_fds}${gate_fd}
"
  done < <(list_slots_for_family "$fam")
  while IFS= read -r slot; do
    [ -n "$slot" ] || continue
    if slot_in_use "$slot" || slot_target_busy "$slot"; then
      while IFS= read -r gate_fd; do slot_gate_lock_release "$gate_fd"; done <<< "$gate_fds"
      return 75
    fi
  done <<< "$slots"
  while IFS= read -r slot; do
    if [ -n "$slot" ]; then rm -rf -- "$slot" || status=$?; fi
  done <<< "$slots"
  # Lock files remain beside the removed slots. Empty directories without locks may go; directories
  # containing a lock inode deliberately remain as the stable namespace for future acquisitions.
  find "$fd" -depth -mindepth 1 -type d -empty -delete 2>/dev/null || true
  while IFS= read -r gate_fd; do slot_gate_lock_release "$gate_fd"; done <<< "$gate_fds"
  return "$status"
}

# Return 75 when a gate or late process owns the slot, 0 only after rm completed under the lock.
delete_slot_with_gate_lock() {
  local slot="${1:-}" gate_fd
  [ -n "$slot" ] || return 1
  slot_gate_lock_acquire "$slot" gate_fd || return 75
  if slot_in_use "$slot" || slot_target_busy "$slot"; then
    slot_gate_lock_release "$gate_fd"
    return 75
  fi
  local status=0
  rm -rf -- "$slot" || status=$?
  slot_gate_lock_release "$gate_fd"
  return "$status"
}

# Cargo releases its build lock before test binaries and doctests finish. Their inherited
# CARGO_TARGET_DIR is the exact slot-level proof that orphan reclamation must still preserve it.
slot_target_busy() {
  local slot="${1:-}"
  [ -n "$slot" ] || return 1
  grep -qzFx "CARGO_TARGET_DIR=$slot" /proc/[0-9]*/environ 2>/dev/null
}

# Operator-manual per-slot pin: `touch <slot>/.pin` exempts ONE slot from every
# automatic eviction (keep-warm trim, LRU budget) without pinning its whole
# family. For slots whose rebuild cost dwarfs their footprint (the fork
# conductor: ~3G on disk, ~45 min to rebuild).
slot_pinned() { [ -n "${1:-}" ] && [ -e "$1/.pin" ]; }

# In use = cargo holds the build lock OR a live process executes from it.
slot_in_use() { slot_locked "$1" || slot_exec_busy "$1"; }

# A family is busy when any of its slots is locked, any live process has its
# CWD inside the family tree, or any live process runs with CARGO_TARGET_DIR
# inside it. The last covers a cargo run past its build phase: `cargo test`
# drops the build lock before tests execute and then compiles doctests against
# build units no lock protects. On 2026-11-17 hash-gc removed a six-hour-old
# cozo unit under a running elohim-storage gate and its doctest step failed
# with "extern location for cozo does not exist" 29 minutes in.
family_busy() {
  local fam="${1:-}" fd
  [ -n "$fam" ] || return 1
  fd="$POOL_ROOT/family/$fam"
  [ -d "$fd" ] || return 1
  local slot
  while IFS= read -r slot; do
    [ -n "$slot" ] || continue
    if slot_locked "$slot" || slot_gate_locked "$slot"; then return 0; fi
  done < <(list_slots_for_family "$fam")
  local pid_dir cwd
  for pid_dir in /proc/[0-9]*; do
    cwd="$(readlink "$pid_dir/cwd" 2>/dev/null)" || continue
    case "$cwd" in "$fd"|"$fd"/*) return 0 ;; esac
  done
  # One grep over every readable environ; an unreadable one (another uid, a
  # process that exited) is skipped, which leaves that process unseen.
  if grep -qzsF "CARGO_TARGET_DIR=$fd/" /proc/[0-9]*/environ 2>/dev/null; then
    return 0
  fi
  return 1
}

# Families that must never be touched by enforce: the main checkout's family
# plus the family of every worktree that has a live subagent process.
#
# FAIL-SAFE (review C2): under detached HEAD (rebase/bisect/sha-checkout)
# detect_family degrades to the directory basename ('elohim'), silently
# UN-protecting the real warm family. If the checkout is detached and no
# explicit family signal exists (env override or .family file), protect
# EVERY family — enforce becomes hygiene-only for that window.
protected_families() {
  local fams="" f wt branch
  branch="$(git -C "$POOL_PARENT_REPO" rev-parse --abbrev-ref HEAD 2>/dev/null || echo)"
  if { [ -z "$branch" ] || [ "$branch" = "HEAD" ]; } \
      && [ -z "${CARGO_TARGET_POOL_FAMILY:-}" ] \
      && [ ! -f "$POOL_PARENT_REPO/.family" ]; then
    list_families
    return
  fi
  f="$(detect_family "$POOL_PARENT_REPO" 2>/dev/null || true)"
  [ -n "$f" ] && fams="$fams $f"
  if [ -d "$POOL_WORKTREES_DIR" ]; then
    for wt in "$POOL_WORKTREES_DIR"/*; do
      [ -d "$wt" ] || continue
      if [ -n "$(find_active_subagent_pids "$wt" 2>/dev/null | head -1)" ]; then
        f="$(detect_family "$wt" 2>/dev/null || true)"
        [ -n "$f" ] && fams="$fams $f"
      fi
    done
  fi
  echo "$fams" | tr ' ' '\n' | sed '/^$/d' | sort -u
}

# All branches under <family>/* merged into dev (local AND origin-remote),
# and dev itself resolvable. Conservative on every edge (review D1/D2):
#   * any git invocation FAILURE → NOT merged (fail-closed, never treat an
#     enumeration error as emptiness)
#   * ZERO attributable <fam>/* branches is ambiguous — branches deleted
#     post-merge (cold) vs a hyphen-form branch (fam-foo) this glob can't
#     see (possibly hot). Disambiguate by tree activity: a fresh family is
#     NOT evictable; only idle-a-week-plus counts as merged-and-gone.
family_all_merged() {
  local fam="${1:-}"
  [ -n "$fam" ] || return 1
  git -C "$POOL_PARENT_REPO" rev-parse --verify dev >/dev/null 2>&1 || return 1
  local out_local out_remote
  out_local="$(git -C "$POOL_PARENT_REPO" branch --list "$fam/*" 2>/dev/null)" || return 1
  out_remote="$(git -C "$POOL_PARENT_REPO" branch -r --list "origin/$fam/*" 2>/dev/null)" || return 1
  if [ -z "$out_local" ] && [ -z "$out_remote" ]; then
    family_fresh_within_days "$fam" 7 && return 1
    return 0
  fi
  local unm
  unm="$(git -C "$POOL_PARENT_REPO" branch --list "$fam/*" --no-merged dev 2>/dev/null)" || return 1
  if printf '%s\n' "$unm" | sed -E 's/^[*+ ]+ ?//' | grep -q .; then
    return 1
  fi
  unm="$(git -C "$POOL_PARENT_REPO" branch -r --list "origin/$fam/*" --no-merged dev 2>/dev/null)" || return 1
  if printf '%s\n' "$unm" | grep -q .; then
    return 1
  fi
  return 0
}

# Any filesystem activity inside the family tree within $days?
# (-print -quit short-circuits on the first fresh file.)
family_fresh_within_days() {
  local fam="$1" days="$2" fd="$POOL_ROOT/family/$fam"
  [ -d "$fd" ] || return 1
  [ -n "$(find "$fd" -mtime "-$days" -print -quit 2>/dev/null)" ]
}

# Freshest activity timestamp (epoch) for a slot — .cargo-lock is touched on
# every build; fall back to marker files, then the dir itself.
slot_age_epoch() {
  local slot="$1" t=0 f m
  for f in "$slot/debug/.cargo-lock" "$slot/release/.cargo-lock" \
           "$slot/.last-build" "$slot/.peak-size"; do
    [ -e "$f" ] || continue
    m="$(stat -c %Y "$f" 2>/dev/null || echo 0)"
    [ "${m:-0}" -gt "$t" ] && t="$m"
  done
  if [ "$t" -eq 0 ]; then
    t="$(stat -c %Y "$slot" 2>/dev/null || echo 0)"
  fi
  echo "$t"
}

# ---------------------------------------------------------------------------
# Stale artifact-hash GC — THE dominant reclaim (measured 2026-06-04: 71% of
# a 321G pool was ~1GB DWARF-laden test/bin executables, most of them
# SUPERSEDED build hashes cargo never collects; e.g. one slot held 13
# distinct ~1GB elohim_storage-<hash> binaries).
#
# CORRECTNESS MODEL (adversarial-review hardened, 2026-06-04):
# Stripping the -<16hex> hash from a filename does NOT identify a unique
# cargo target — a [[bin]] and the package lib's unit-test executable can
# share a name (elohim-storage does), and same-named integration tests can
# exist across crates. "Newest by mtime" only proves supersession WITHIN one
# target. So:
#   * no-extension executables are grouped by stem + the first source path
#     from their sibling .d file (src/main.rs vs src/lib.rs vs tests/x.rs
#     distinguishes bin / lib-test / integration-test targets). Executables
#     with no .d sibling are NEVER touched (unclassifiable → conservative).
#   * files with st_nlink > 1 are NEVER deleted (cargo hardlink-uplifts the
#     current bin/lib to the profile root — nlink>1 means "current").
#   * files younger than $min_age_h hours are NEVER touched — closes the
#     race where a just-built test binary is deleted between build and
#     execution (the build lock is released before tests run, so
#     slot_locked/family_busy cannot see the execution phase).
#   * .rlib/.so dep artifacts keep the simple stem grouping (one lib target
#     per crate); a wrong pick there costs one dep recompile, not an exec
#     failure.
#
# Only files >= $min_mb are considered — bounds the find cost and the risk
# surface to the artifacts that actually matter.
#
# Output: <bytes>\t<path>
list_stale_artifact_hashes() {
  local root="${1:-$POOL_ROOT/family}" keep="${2:-1}" min_mb="${3:-64}" min_age_h="${4:-6}"
  [ -d "$root" ] || return 0
  # Cargo 1.100 stores complete units under build/<package>/<hash>/.
  # Keep the legacy deps walk below unchanged for older toolchain slots.
  python3 "$(dirname "${BASH_SOURCE[0]}")/pool-artifact-hashes.py" \
    "$root" "$keep" "$min_mb" "$min_age_h" || return
  local min_age_min=$((min_age_h * 60))
  find "$root" -type d -name deps 2>/dev/null \
    | while IFS= read -r deps; do
      find "$deps" -maxdepth 1 -type f -size "+${min_mb}M" -mmin "+${min_age_min}" \
        -printf '%T@\t%s\t%n\t%p\n' 2>/dev/null \
        | while IFS="$(printf '\t')" read -r mt sz nl p; do
            local n cls stem src dfile
            n="${p##*/}"
            cls=""
            case "$n" in
              *.rlib) cls=".rlib"; n="${n%.rlib}" ;;
              *.so)   cls=".so";   n="${n%.so}" ;;
              *.*)    continue ;;   # .d/.rmeta/etc — not our mass
            esac
            case "$n" in
              *-[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f])
                stem="${n%-*}" ;;
              *) continue ;;        # no cargo hash suffix → skip
            esac
            src="-"
            if [ -z "$cls" ]; then
              # no-extension executable: disambiguate distinct targets via
              # the .d sibling's first source path; no .d → never touch.
              dfile="${p}.d"
              [ -f "$dfile" ] || continue
              src="$(sed -n '1s/^[^:]*: *//p' "$dfile" 2>/dev/null | awk '{print $1}')"
              [ -n "$src" ] || continue
            fi
            printf '%s\t%s\t%s\t%s\t%s\n' "$mt" "$sz" "$nl" "${stem}${cls}|${src}" "$p"
          done \
        | sort -t"$(printf '\t')" -k4,4 -k1,1gr \
        | awk -F'\t' -v keep="$keep" '{
            if ($4!=prev) { prev=$4; kept=0 }
            if ($3+0 > 1) { kept++; next }   # hardlink-uplifted = current → keep
            if (kept < keep) { kept++; next } # newest singles → keep
            print $2 "\t" $5
          }'
    done
}

stale_artifact_hash_bytes() {
  list_stale_artifact_hashes "${1:-$POOL_ROOT/family}" "${2:-1}" "${3:-64}" "${4:-6}" \
    | awk -F'\t' '{sum+=$1} END {print sum+0}'
}

# Prune stale artifact hashes under $root. yes=1 applies; else dry-run lines.
prune_stale_artifact_hashes() {
  local root="${1:-$POOL_ROOT/family}" keep="${2:-1}" min_mb="${3:-64}" min_age_h="${4:-6}" yes="${5:-0}"
  list_stale_artifact_hashes "$root" "$keep" "$min_mb" "$min_age_h" \
    | while IFS="$(printf '\t')" read -r bytes path; do
      if [ "$yes" = "1" ]; then
        # Only the new-layout reader emits directories (one complete unit).
        if [ -d "$path" ] && [ ! -L "$path" ]; then
          rm -rf -- "$path" 2>/dev/null
        else
          rm -f -- "$path" 2>/dev/null
        fi && \
          printf 'removed\t%s\t%s\n' "$(human_bytes "$bytes")" "$path"
      else
        printf 'would-remove\t%s\t%s\n' "$(human_bytes "$bytes")" "$path"
      fi
    done
}

# ---------------------------------------------------------------------------
# enforce_pool — the deterministic pool reconciler (ccache semantics: bounded
# cache, automatic eviction, no human in the loop). Policy comes from
# pool-policy.json. Called by cargo-pool enforce, the SessionStart async hook
# (clean-caches.sh), the Stop hook (pool-postflight.sh), and .husky/pre-push
# under disk pressure.
#
# Unconditional hygiene (junk by definition — runs every time):
#   1. stale incremental hash dirs   (> stale_incremental_days)
#   2. stale artifact-hash copies    (keep newest K per stem; skips BUSY
#      families only — protected families are included: their newest hash
#      and hardlink-uplifted current artifacts survive by construction)
#   3. legacy native targets outside the pool + stale node_modules
# Disposition pass (the operator's standing decisions):
#   4. evict-on-merge families whose <fam>/* branches are all merged;
#      ttl families idle past ttl_days; keep-warm families trimmed to max_gb
# Budget pass (useful-but-evictable warm caches, LRU):
#   5. while pool > pool_max_gb OR volume > volume_soft_pct: evict the
#      oldest unprotected unlocked slot (release profiles biased to go first)
#
# Guards at every destructive step: protected families (active session +
# live-PID worktrees) are never EVICTED — only their own keep-warm bound
# applies, slot-granular; in-use slots (flock held, or a live process
# executing from the slot) and pinned slots (<slot>/.pin) are never touched;
# a pool-level flock makes concurrent enforce runs a no-op.
#
# enforce_pool <apply:0|1> <quiet:0|1>   (apply=0 → dry-run, prints plan)
enforce_pool() {
  local apply="${1:-0}" quiet="${2:-0}"
  local say
  if [ "$quiet" = "1" ]; then say() { :; }; else say() { echo "[enforce] $*"; }; fi

  pool_init

  # Concurrency: one enforce at a time, ever. fd 9 is explicitly closed on
  # every return path (review D5: a leaked fd into a sourcing hook process
  # would hold the advisory lock past the run, and a second in-process call
  # re-exec'ing 9>> would silently drop the first one's lock).
  exec 9>>"$POOL_ROOT/.enforce-lock" || { say "cannot open enforce lock"; return 0; }
  if ! flock -n 9 2>/dev/null; then
    say "another enforce is running — skipping"
    exec 9>&-
    return 0
  fi

  local protected
  protected="$(protected_families | tr '\n' ' ' | sed 's/ $//')"
  say "policy: pool<=$(policy_pool_max_gb)G vol<=$(policy_soft_pct)% (hard $(policy_hard_pct)%) | protected: ${protected:-none} | mode: $([ "$apply" = 1 ] && echo APPLY || echo dry-run)"

  local freed=0 fam

  # -- 1. stale incrementals ------------------------------------------------
  local days b1
  days="$(policy_stale_days)"
  b1="$(stale_incremental_bytes "$days")"
  if [ "${b1:-0}" -gt 0 ]; then
    say "1 stale-incrementals (>${days}d): $(human_bytes "$b1")"
    prune_stale_incrementals "$days" "$apply" | sed 's/^/[enforce]   /'
    [ "$apply" = 1 ] && { freed=$((freed + b1)); enforce_log stale-incrementals "pool" "$b1"; }
  else
    say "1 stale-incrementals: clean"
  fi

  # -- 2. stale artifact hashes (non-busy families; protected families INCLUDED)
  # Superseded hashes are junk by definition: the newest per stem and every
  # hardlink-uplifted current artifact survive, so the active family's warm
  # cache is untouched. Protection used to skip this step, which is how the
  # active family carried 8.5G of dead hashes for weeks (2026-08-28). The one
  # real hazard is a cargo mid-build, and family_busy already guards that.
  local keep min_mb min_age_h
  keep="$(policy_hash_keep)"; min_mb="$(policy_hash_min_mb)"; min_age_h="$(policy_hash_min_age_hours)"
  for fam in $(list_families); do
    if family_busy "$fam"; then say "2 hash-gc $fam: skipped (busy)"; continue; fi
    local b2
    b2="$(stale_artifact_hash_bytes "$POOL_ROOT/family/$fam" "$keep" "$min_mb" "$min_age_h")"
    if [ "${b2:-0}" -gt 0 ]; then
      say "2 hash-gc $fam: $(human_bytes "$b2") in superseded build hashes (>${min_age_h}h old, per-target grouped, hardlinked-current exempt)"
      prune_stale_artifact_hashes "$POOL_ROOT/family/$fam" "$keep" "$min_mb" "$min_age_h" "$apply" | sed 's/^/[enforce]   /'
      [ "$apply" = 1 ] && { freed=$((freed + b2)); enforce_log stale-hashes "$fam" "$b2"; }
    fi
  done

  # -- 3. legacy targets + stale node_modules -------------------------------
  # One walk each: the listing that is summed is the listing that is cleaned.
  local b3a b3b l3a l3b dry3=1
  [ "$apply" = 1 ] && dry3=0
  l3a="$(list_legacy_targets native 2>/dev/null)"
  b3a="$(printf '%s\n' "$l3a" | pool_sum_bytes)"
  if [ "${b3a:-0}" -gt 268435456 ]; then
    say "3 legacy-targets: $(human_bytes "$b3a")"
    clean_legacy_native_targets "$dry3" "$l3a" | sed 's/^/[enforce]   /'
    [ "$apply" = 1 ] && { freed=$((freed + b3a)); enforce_log legacy-targets "repo" "$b3a"; }
  fi
  l3b="$(list_node_modules stale 2>/dev/null)"
  b3b="$(printf '%s\n' "$l3b" | pool_sum_bytes)"
  if [ "${b3b:-0}" -gt 268435456 ]; then
    say "3 stale-node_modules: $(human_bytes "$b3b")"
    clean_node_modules stale "$dry3" "$l3b" | sed 's/^/[enforce]   /'
    [ "$apply" = 1 ] && { freed=$((freed + b3b)); enforce_log stale-node-modules "repo" "$b3b"; }
  fi

  # -- 4. dispositions -------------------------------------------------------
  for fam in $(list_families); do
    local disp fd fb
    disp="$(policy_family_disposition "$fam")"
    fd="$POOL_ROOT/family/$fam"
    # Protection exempts a family from EVICTION (evict-on-merge / ttl / LRU),
    # not from its own keep-warm bound: the active family is the one that
    # grows, so a cap that pauses while anyone is working never binds (dev
    # sat at 96G under a 60G cap — 2026-08-28). keep-warm trims are
    # slot-granular and skip every in-use / pinned / linked / freshest-per-
    # crate slot, so they are safe on the family you are working in.
    case " $protected " in *" $fam "*) [ "$disp" = keep-warm ] || continue ;; esac
    if family_busy "$fam"; then say "4 $fam: skipped (busy)"; continue; fi
    if family_has_linked_slots "$fam" && [ "$disp" != keep-warm ]; then
      say "4 $fam: skipped (linked slot lifecycle is operator-owned)"
      continue
    fi
    case "$disp" in
      evict-on-merge)
        if family_all_merged "$fam"; then
          fb="$(dir_disk_bytes "$fd")"
          say "4 $fam: evict-on-merge — all $fam/* branches merged ($(human_bytes "$fb"))"
          if [ "$apply" = 1 ]; then
            if delete_family_with_gate_locks "$fam"; then
              freed=$((freed + fb)); enforce_log evict-on-merge "$fam" "$fb"
            else
              say "4 $fam: skipped (slot gate lock became busy)"
            fi
          fi
        fi
        ;;
      ttl)
        local ttl
        ttl="$(policy_family_ttl_days "$fam")"
        if ! family_fresh_within_days "$fam" "$ttl"; then
          fb="$(dir_disk_bytes "$fd")"
          say "4 $fam: ttl — idle >${ttl}d ($(human_bytes "$fb"))"
          if [ "$apply" = 1 ]; then
            if delete_family_with_gate_locks "$fam"; then
              freed=$((freed + fb)); enforce_log ttl-evict "$fam" "$fb"
            else
              say "4 $fam: skipped (slot gate lock became busy)"
            fi
          fi
        fi
        ;;
      keep-warm)
        local cap
        cap="$(policy_family_max_gb "$fam")"
        if [ "${cap:-0}" -gt 0 ]; then
          # The trim loop runs in this shell (its candidate list is the
          # process substitution), so the freed tally survives the call.
          ENFORCE_TRIM_FREED_B=0
          trim_family_to_gb "$fam" "$cap" "$apply" "$quiet"
          freed=$((freed + ENFORCE_TRIM_FREED_B))
        fi
        ;;
      pin) : ;;
    esac
  done

  # -- 5. LRU budget trim ----------------------------------------------------
  # Evicts oldest unprotected slots until pool <= pool_max_gb AND volume <=
  # soft_pct. keep-warm/pin families are exempt (their size is governed by
  # their own max_gb trim in step 4). Dry-run simulates: removed slots go on
  # a skip-list and the volume %% is recomputed from simulated freed bytes.
  local pool_b max_b pct soft
  pool_b="$(pool_disk_bytes)"
  max_b=$(( $(policy_pool_max_gb) * 1073741824 ))
  soft="$(policy_soft_pct)"
  local vol_total_kb vol_used_kb sim_freed=0
  vol_total_kb="$(df -P "$POOL_PARENT_REPO" 2>/dev/null | awk 'NR==2 {print $2}')"
  vol_used_kb="$(df -P "$POOL_PARENT_REPO" 2>/dev/null | awk 'NR==2 {print $3}')"
  local lru_guard=0 lru_skip=""
  while :; do
    if [ "$apply" = 1 ] || [ -z "${vol_total_kb:-}" ] || [ "${vol_total_kb:-0}" -le 0 ]; then
      pct="$(disk_pct_used)"
    else
      # dry-run: simulate — subtract planned frees from the df snapshot
      pct=$(( (vol_used_kb - sim_freed / 1024) * 100 / vol_total_kb ))
    fi
    [ "${pool_b:-0}" -le "$max_b" ] && [ "${pct:-0}" -le "$soft" ] && break
    lru_guard=$((lru_guard + 1)); [ "$lru_guard" -gt 50 ] && break
    local victim
    victim="$(pick_lru_slot "$protected" "$lru_skip")"
    if [ -z "$victim" ]; then
      say "5 budget still exceeded (pool $(human_bytes "$pool_b"), vol ${pct:-?}%) but no evictable slots remain (keep-warm/pin/protected/locked exempt)"
      break
    fi
    local vb
    vb="$(dir_disk_bytes "$victim")"
    lru_skip="$lru_skip
$victim"
    # TOCTOU recheck (review D3): a cargo may have taken the slot between
    # pick and now (the du above can take seconds on a big slot).
    if slot_locked "$victim" || slot_gate_locked "$victim"; then
      say "5 lru-evict: $victim — became locked, skipping"
      continue
    fi
    say "5 lru-evict: $victim ($(human_bytes "$vb"))"
    if [ "$apply" = 1 ]; then
      if delete_slot_with_gate_lock "$victim"; then
        freed=$((freed + vb)); pool_b=$((pool_b - vb)); enforce_log lru-evict "$victim" "$vb"
      else
        say "5 lru-evict: $victim — gate lock or process became busy, skipping"
        continue
      fi
    else
      pool_b=$((pool_b - vb)); sim_freed=$((sim_freed + vb))
    fi
  done

  # Stamp pool size for cheap readers (cargo-disk-guard.py, status).
  if [ "$apply" = 1 ]; then
    pool_disk_bytes > "$POOL_ROOT/.pool-size-bytes" 2>/dev/null || true
  fi

  if [ "$apply" = 1 ]; then
    say "done — freed $(human_bytes "$freed"); volume now $(disk_human_summary) ($(disk_pct_used)%)"
  else
    say "done — dry-run plan above (apply with: cargo-pool enforce --yes); volume currently $(disk_human_summary) ($(disk_pct_used)%)"
  fi
  enforce_log summary "pool" "$freed" "apply=$apply"
  exec 9>&-
  return 0
}

# Trim a keep-warm family down to its max_gb. What survives, always:
#   - the freshest slot of every workspace key (crate dir) built within
#     keep_warm_slot_days — one warm cache per crate you are actually working
#     on, never just one per family (a monorepo family holds many crates);
#   - pinned slots (<slot>/.pin), linked slots, and in-use slots (cargo lock
#     held, or a live process executing from the slot — the local mesh runs
#     out of its slots).
# Everything else is a candidate: release-profile slots first (oldest first),
# then the rest oldest first, until the family is under its cap. A cap that
# cannot be met by evicting candidates is reported, never forced.
trim_family_to_gb() {
  local fam="$1" cap_gb="$2" apply="${3:-0}" quiet="${4:-0}"
  local say
  if [ "$quiet" = "1" ]; then say() { :; }; else say() { echo "[enforce] $*"; }; fi
  local fd="$POOL_ROOT/family/$fam"
  [ -d "$fd" ] || return 0
  local cap_b=$((cap_gb * 1073741824))
  local size
  size="$(dir_disk_bytes "$fd")"
  [ "${size:-0}" -le "$cap_b" ] && return 0
  local window_days cutoff
  window_days="$(policy_keep_warm_slot_days)"
  cutoff=$(( $(date +%s) - window_days * 86400 ))
  # Freshest slot per workspace key (the slot's parent dir), if within window.
  local keep="" key s t best best_t
  for key in $(list_slots_for_family "$fam" | xargs -r -n1 dirname | sort -u); do
    best=""; best_t=0
    for s in "$key"/*; do
      [ -d "$s" ] || continue
      t="$(slot_age_epoch "$s")"
      if [ "${t:-0}" -gt "$best_t" ]; then best_t="$t"; best="$s"; fi
    done
    if [ -n "$best" ] && [ "$best_t" -ge "$cutoff" ]; then
      keep="${keep}${best}
"
    fi
  done
  say "4 $fam: keep-warm over cap ($(human_bytes "$size") > ${cap_gb}G) — trimming; warm set kept (freshest per crate built <${window_days}d): $(printf '%s' "$keep" | grep -c .)"
  local slot sb
  while IFS= read -r slot; do
    [ -n "$slot" ] || continue
    [ "${size:-0}" -le "$cap_b" ] && break
    [ -L "$slot" ] && continue
    if printf '%s' "$keep" | grep -qxF -- "$slot"; then continue; fi
    if slot_pinned "$slot"; then continue; fi
    if slot_in_use "$slot" || slot_gate_locked "$slot"; then say "4 $fam: keep $slot (in use)"; continue; fi
    sb="$(dir_disk_bytes "$slot")"
    say "4 $fam: trim $slot ($(human_bytes "$sb"), last built $(date -u -d @"$(slot_age_epoch "$slot")" +%F))"
    if [ "$apply" = 1 ]; then
      if delete_slot_with_gate_lock "$slot"; then
        size=$((size - sb)); ENFORCE_TRIM_FREED_B=$((ENFORCE_TRIM_FREED_B + sb)); enforce_log keep-warm-trim "$slot" "$sb"
      else
        say "4 $fam: keep $slot (gate lock or process became busy)"
        continue
      fi
    else
      size=$((size - sb))
    fi
  done < <(
    # order: release profile slots oldest-first, then the rest oldest-first
    for s in $(list_slots_for_family "$fam"); do
      printf '%s\t%s\t%s\n' "$(case "$s" in */release|*/release-wt-*) echo 0 ;; *) echo 1 ;; esac)" "$(slot_age_epoch "$s")" "$s"
    done | sort -t"$(printf '\t')" -k1,1n -k2,2n | cut -f3
  )
  if [ "${size:-0}" -gt "$cap_b" ]; then
    say "4 $fam: still over cap after trim ($(human_bytes "$size") > ${cap_gb}G) — the warm-per-crate set alone exceeds the cap; shrink it via build profiles or raise families.$fam.max_gb"
  fi
}

# Oldest unprotected, unlocked slot across all families. Release-profile
# slots are biased to evict first (treated as 30d older). keep-warm and pin
# families are exempt — their size is governed by their own disposition.
# $2 (optional): newline-separated skip-list of already-chosen victims
# (dry-run simulation support).
pick_lru_slot() {
  local protected=" ${1:-} " skip="${2:-}"
  local best="" best_t=9999999999 fam slot t disp
  for fam in $(list_families); do
    case "$protected" in *" $fam "*) continue ;; esac
    disp="$(policy_family_disposition "$fam")"
    case "$disp" in keep-warm|pin) continue ;; esac
    # Same busy-guard as steps 2/4 (review D3): a momentarily-unlocked but
    # actively-used family must not lose slots to the budget pass.
    if family_busy "$fam"; then continue; fi
    while IFS= read -r slot; do
      [ -n "$slot" ] || continue
      case "$skip" in *"$slot"*) continue ;; esac
      [ -L "$slot" ] && continue
      if slot_pinned "$slot" || slot_in_use "$slot" || slot_gate_locked "$slot"; then continue; fi
      t="$(slot_age_epoch "$slot")"
      case "$slot" in */release|*/release-wt-*) t=$((t - 2592000)) ;; esac
      if [ "${t:-0}" -lt "$best_t" ]; then best_t="$t"; best="$slot"; fi
    done < <(list_slots_for_family "$fam")
  done
  echo "$best"
}

# Append one JSON enforcement record to pool.log.
enforce_log() {
  local action="$1" target="$2" bytes="${3:-0}" note="${4:-}"
  local line
  line="$(jq -nc \
    --arg ts "$(now_iso)" --arg event enforce \
    --arg action "$action" --arg target "$target" \
    --argjson bytes "${bytes:-0}" --arg note "$note" \
    '{ts:$ts,event:$event,action:$action,target:$target,bytes:$bytes} as $b
     | if ($note | length) > 0 then $b + {note:$note} else $b end' 2>/dev/null)" || return 0
  echo "$line" >> "$(pool_log_path)" 2>/dev/null || true
}

# ---------------------------------------------------------------------------
# Uncommitted-orphan scan — worktrees with dirty status AND no active
# subagent. These are crash-recovery candidates: fmt drift from a dead
# agent, half-finished work after a workspace restart, etc. Don't auto-
# clean; surface for operator triage via `cargo-pool orphans`.
#
# Output (tab-separated): <worktree> <branch> <dirty_count> <first_paths>
list_uncommitted_orphans() {
  [ -d "$POOL_WORKTREES_DIR" ] || return 0
  local wt
  for wt in "$POOL_WORKTREES_DIR"/*; do
    [ -d "$wt" ] || continue
    git -C "$wt" rev-parse HEAD >/dev/null 2>&1 || continue
    local dirty; dirty="$(git -C "$wt" status --porcelain 2>/dev/null)"
    [ -n "$dirty" ] || continue
    # Skip if any subagent process has CWD inside this worktree.
    local pids; pids="$(find_active_subagent_pids "$wt" 2>/dev/null | head -1)"
    [ -n "$pids" ] && continue
    local branch count first
    branch="$(git -C "$wt" rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)"
    count="$(printf '%s\n' "$dirty" | wc -l | tr -d ' ')"
    first="$(printf '%s\n' "$dirty" | head -5 | awk '{print $NF}' | tr '\n' '|' | sed 's/|$//')"
    printf '%s\t%s\t%s\t%s\n' "$wt" "$branch" "$count" "$first"
  done
}
