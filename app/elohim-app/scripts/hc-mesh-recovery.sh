#!/usr/bin/env bash
# hc-mesh-recovery.sh — the churn primitive of the two-peer harness.
#
#   hc-mesh-recovery.sh <warm|cold> <recovering-peer> [--label k=v ...]
#
# One peer holds the other's full recoverable state. This script INFLICTS the
# loss and TIMES the recovery from the survivor, then writes one record. It is
# the resiliency saga's own demand (ch.1-2 awaken/form, 5-7 co-steward/converge/
# custody, 11 pull queue finishes), read from the recovering peer's HTTP
# surface only — never a filesystem diff (blob layouts differ per transport).
#
#   warm   stop the peer's storage; wipe DocStore + content db + blobs + caches;
#          keep identity.key/iroh.key (same transport identity, same agent).
#   cold   warm + identity.key + iroh.key: a NEW libp2p PeerId and iroh NodeId.
#          Declared limit: the conductor agent key survives (sandboxes are not
#          regenerated here) — cold join is a new TRANSPORT identity, not yet a
#          new agent. Regenerating one sandbox is a separate row.
#
# Backpressure witness (spec §3.5): the SURVIVOR's conductor is the one being
# hammered while the loser re-acquires. Both peers' max
# `recv_validation_receipt_received elapsed_s` during the window is recorded —
# a sync that destabilises a conductor shows up here as seconds, per transport.
#
# "Recovered" = five legs, all true (spec §3.3):
#   P0 /sync/v1/elohim/docs total == survivor's
#   P1 every survivor content row with a blobCid: /db/content/<id> 200 + equal blobCid
#   P2 GET /blob/<hash> 200 on the recovering peer for each of those hashes
#   P3 /p2p/status pull: what the peer promised to keep is here (caughtUp, or a
#      completed reconcile with nothing promised), and what was asked of it while
#      it recovered (pull.requested) has arrived too; no failure in either
#   P4 doorway A and B both 200 on /db/content/elohim-host-landing
#
# Sourceable with RECOVERY_SOURCE_ONLY=1 (unit tests use the functions).
set -u
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
RECOVERY_DEADLINE_SECS="${RECOVERY_DEADLINE_SECS:-900}"
RECOVERY_POLL_SECS="${RECOVERY_POLL_SECS:-5}"
RECOVERY_DOORWAY_A="${RECOVERY_DOORWAY_A:-http://localhost:${DOORWAY_PORT:-8888}}"
RECOVERY_DOORWAY_B="${RECOVERY_DOORWAY_B:-http://localhost:${DOORWAY_B_PORT:-8889}}"
RECOVERY_LANDING_PATH="${RECOVERY_LANDING_PATH:-/db/content/elohim-host-landing}"
MESH_DIR="${MESH_DIR:-$REPO_ROOT/genesis/local-dev/household-dowell}"
# Durable evidence (backlog mesh-recovery-timeline-not-durable, 2026-08-25): the old $MESH_DIR
# default lived in /tmp and died with the devspace container — the 13-row 2026-08-24 series
# vanished that way. The timeline lives under the repo (gitignored like the sprint reports), and
# $MESH_DIR/recovery-timeline.jsonl becomes a symlink so every reader that still uses that path
# (recovery-timeline.py --table, the matrix's before/after line count) sees the same file.
RECOVERY_REPORTS_DIR="${RECOVERY_REPORTS_DIR:-$REPO_ROOT/genesis/a2o/reports/recovery}"
RECOVERY_TIMELINE="${RECOVERY_TIMELINE:-$RECOVERY_REPORTS_DIR/recovery-timeline.jsonl}"

recovery_timeline_path() { # -> the durable timeline path; migrates a legacy /tmp file once, then symlinks
  mkdir -p "$RECOVERY_REPORTS_DIR" "$MESH_DIR"
  local legacy="$MESH_DIR/recovery-timeline.jsonl"
  if [ -e "$legacy" ] && [ ! -L "$legacy" ]; then
    cat "$legacy" >> "$RECOVERY_TIMELINE" && rm -f "$legacy"
  fi
  [ -L "$legacy" ] || ln -sfn "$RECOVERY_TIMELINE" "$legacy"
  printf '%s\n' "$RECOVERY_TIMELINE"
}

rlog() { printf 'recovery[%s]: %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$1"; }

recovery_snapshot() { # <survivor-http-port> -> JSON on stdout
  local port="$1"
  python3 - "$port" <<'PY'
import json, sys, urllib.request
port = sys.argv[1]
def get(p):
    with urllib.request.urlopen(f"http://localhost:{port}{p}", timeout=20) as r: return json.load(r)
stats = get("/db/stats")
content = int(stats.get("contentCount", 0) or 0)
# `/db/content` applies offset/limit before reach filtering and does not return a
# total. Bound the scan by the unfiltered stats count so a restricted page (or
# an old blob-bearing fixture pushed beyond page one by a full corpus import)
# cannot make a healthy survivor look vacuous.
page_size = 500
items = []
for offset in range(0, content, page_size):
    page = get(f"/db/content?limit={page_size}&offset={offset}")
    items.extend(page.get("items", []))
print(json.dumps({
  "docs": get("/sync/v1/elohim/docs?limit=1").get("total", 0),
  "content": content,
  "rows": [{"id": i["id"], "blobCid": i["blobCid"]} for i in items if i.get("blobCid")],
}))
PY
}

recovery_refuse_vacuous() { # <snapshot-file> [survivor-name] -> rc 0 iff the
  # snapshot holds a measurable corpus (rows>0 AND docs>0 AND content>0); rc 6
  # and a "vacuous" rlog line otherwise. A survivor emptied by a prior FAILED
  # recovery (the loser stayed empty, then the matrix alternated roles onto
  # it) yields 0 blob-bearing rows and docs=0 — P0/P1/P2 would then pass BY
  # CONSTRUCTION against nothing, reporting a misleading "P3/P4-only" red.
  # Called BEFORE any kill/wipe so a refusal touches nothing.
  # RECOVERY_ALLOW_EMPTY_SURVIVOR=1 bypasses (tests/fanout debugging only).
  local snap="$1" surv="${2:-unknown}" n_rows n_docs n_content
  read -r n_rows n_docs n_content < <(python3 -c '
import json, sys
s = json.load(open(sys.argv[1]))
print(len(s.get("rows", [])), s.get("docs", 0), s.get("content", 0))
' "$snap")
  if [ "$n_rows" -eq 0 ] || [ "$n_docs" -eq 0 ] || [ "$n_content" -eq 0 ]; then
    if [ "${RECOVERY_ALLOW_EMPTY_SURVIVOR:-0}" = "1" ]; then
      rlog "survivor $surv holds rows=$n_rows docs=$n_docs content=$n_content — vacuous, but RECOVERY_ALLOW_EMPTY_SURVIVOR=1 bypasses refusal"
      return 0
    fi
    rlog "survivor $surv holds rows=$n_rows docs=$n_docs content=$n_content — a measurement against an empty survivor is vacuous; refusing"
    return 6
  fi
  return 0
}

recovery_predicate() { # <snapshot-file> <recovering-http-port> -> "P0=.. P1=.. P2=.. P3=.. P4=.."; rc 0 iff all 1
  local snap="$1" port="$2"
  python3 - "$snap" "$port" "$RECOVERY_DOORWAY_A" "$RECOVERY_DOORWAY_B" "$RECOVERY_LANDING_PATH" <<'PY'
import json, sys, urllib.request, urllib.error, urllib.parse
snap, port, dwa, dwb, landing = sys.argv[1:6]
s = json.load(open(snap))
def code(url):
    # Read the body BEFORE the `with` exits: urlopen's context manager closes
    # the underlying connection on return, so handing back the response
    # object itself (post-close) leaves callers reading an exhausted stream.
    try:
        with urllib.request.urlopen(url, timeout=15) as r: return r.status, r.read()
    except urllib.error.HTTPError as e: return e.code, None
    except Exception: return 0, None
def getj(p):
    c, body = code(f"http://localhost:{port}{p}")
    return json.loads(body) if c == 200 and body else None
docs = getj("/sync/v1/elohim/docs?limit=1")
p0 = int(bool(docs) and docs.get("total") == s["docs"])
p1 = 1; p2 = 1
p1_bad = []; p2_bad = []
for row in s["rows"]:
    # Quote the id: 2,306 seeded slugs carry spaces, and an unquoted space is an
    # InvalidURL that this leg used to read as "absent" (2026-08-29) — a URL
    # grammar failure counted as a replication failure. safe='' so a '/' in an
    # id cannot re-route either.
    j = getj(f"/db/content/{urllib.parse.quote(row['id'], safe='')}")
    if not j or j.get("blobCid") != row["blobCid"]:
        p1 = 0
        p1_bad.append(f"{row['id']}={'absent' if not j else (j.get('blobCid') or 'null')[:16]}")
    if code(f"http://localhost:{port}/blob/{row['blobCid']}")[0] != 200:
        p2 = 0
        p2_bad.append(f"{row['id']}:{row['blobCid'][:16]}")
# Name the failing legs' ids (to stderr so the caller's `legs=$(...)` stays one line):
# a red bit with no id behind it is a plateau nobody can act on.
if p1_bad or p2_bad:
    print(f"recovery-detail: P1-bad={len(p1_bad)} [{' '.join(p1_bad[:6])}] P2-bad={len(p2_bad)} [{' '.join(p2_bad[:6])}]", file=sys.stderr)
st = getj("/p2p/status") or {}
pull = st.get("pull") or {}
# A wiped peer has no promised pin until somebody sets one: total 0 on a
# completed reconcile is then the answer, as in fleet-quiesce-gate.sh. The
# recovery must also finish what the reads above asked for. `requested` is
# absent on a build older than the field, which counted it in the totals.
asked = pull.get("requested") or {}
held = pull.get("caughtUp") is True or (pull.get("total") == 0 and pull.get("pending") == 0)
p3 = int(
    held
    and pull.get("failed", 1) == 0
    and asked.get("fetched", 0) >= asked.get("total", 0)
    and asked.get("failed", 0) == 0
)
import os
if os.environ.get("MESH_DOORWAYS", "1") == "0":
    p4 = "-"   # skipped, not passed: there are no doorways to serve through
else:
    p4 = int(code(dwa + landing)[0] == 200 and code(dwb + landing)[0] == 200)
print(f"P0={p0} P1={p1} P2={p2} P3={p3} P4={p4}")
sys.exit(0 if p0 and p1 and p2 and p3 and p4 != 0 else 1)
PY
}

# Backpressure witness: max conductor receipt latency logged by each peer since t0.
# Defined here (above the RECOVERY_SOURCE_ONLY gate) so unit tests can source it
# alongside recovery_snapshot/recovery_predicate.
#
# Reads the CONDUCTOR's own log, never elohim-storage's: recv_validation_receipt_received
# is emitted by holochain_p2p (elohim/holochain-conductor/crates/holochain_p2p/src/spawn/
# actor.rs, warn! at elapsed_s>=5) — that output lands in
# $LOCAL_DEV_DIR/.sandbox_run_log.<peer> (a peer restarted individually, e.g.
# conductors-restart) or the shared $LOCAL_DEV_DIR/.sandbox_run_log (all conductors
# launched together by `start`) — never $LOGDIR/<peer>.log, which is elohim-storage's
# own log and never carries this line. LOCAL_DEV_DIR comes from hc-mesh.sh.
receipt_log_for() { # <peer> -> the conductor log this peer's witness should read
  local per="$LOCAL_DEV_DIR/.sandbox_run_log.$1"
  if [ -f "$per" ]; then echo "$per"; else echo "$LOCAL_DEV_DIR/.sandbox_run_log"; fi
}
receipt_scope_for() { # <peer> -> "per-peer" | "mesh-wide" — which log receipt_log_for picked
  if [ -f "$LOCAL_DEV_DIR/.sandbox_run_log.$1" ]; then echo "per-peer"; else echo "mesh-wide"; fi
}
receipt_max() { # <peer> <since-epoch> -> max elapsed_s, or the literal "null" if the
  # log is missing/unreadable or has no in-window sample (rc 0 either way — never
  # let a missing log destroy the caller's record).
  local log; log="$(receipt_log_for "$1")"
  python3 - "$log" "$2" <<'PY2'
import re, sys, datetime
log, since = sys.argv[1], int(sys.argv[2]); mx = None
# Strip ANSI SGR escapes BEFORE matching: the real tracing-formatter output
# interleaves them between field name/`=`/value (e.g.
# `\x1b[3melapsed_s\x1b[0m=\x1b[0m5.01...`), and an unstripped
# `elapsed_s[^0-9]*([0-9.]+)` pattern latches onto the first digit it meets —
# which can be the `0` inside a `\x1b[0m` reset code, not the real value.
ansi = re.compile(r'\x1b\[[0-9;]*[A-Za-z]')
pat = re.compile(r'(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)[^\n]*elapsed_s=([0-9.]+)[^\n]*recv_validation_receipt_received')
try:
    fh = open(log, errors="replace")
except OSError:
    fh = None
if fh is not None:
    with fh:
        for raw in fh:
            line = ansi.sub('', raw)
            m = pat.search(line)
            if not m: continue
            ts = datetime.datetime.strptime(m.group(1), "%Y-%m-%dT%H:%M:%S").replace(tzinfo=datetime.timezone.utc).timestamp()
            if ts >= since:
                v = float(m.group(2))
                if mx is None or v > mx: mx = v
print("null" if mx is None else f"{mx:.1f}")
PY2
}

# Pre-kill capture (Critical-2): mirrors restart_storage's live branch in
# hc-mesh.sh — read /proc/<pid>/environ to EOF with python (never cp/copyFile,
# which yields 0 bytes on procfs) and readlink /proc/<pid>/exe (stripped of a
# trailing " (deleted)") — BEFORE anything is killed or wiped. Without this,
# restart_storage falls to its stale-capture branch once the pid is gone; after
# an explicit household recast (`MESH_RESET=1 just mesh start`) that capture
# carries a STALE AGENT_PUBKEY, and with no capture at all the peer
# cannot come back. Refuses (rc 5) rather than inflict loss with no way home.
recovery_capture_peer() { # <peer> <pid-or-empty> -> writes $MESH_DIR/storage-restart/<peer>.{environ,exe}
  local peer="$1" pid="${2:-}" workdir="$MESH_DIR/storage-restart" envfile exefile exe
  mkdir -p "$workdir"
  envfile="$workdir/$peer.environ"; exefile="$workdir/$peer.exe"
  if [ -n "$pid" ] && [ -r "/proc/$pid/environ" ]; then
    python3 - "$pid" "$envfile" <<'PY'
import sys
pid, destination = sys.argv[1:]
with open(f"/proc/{pid}/environ", "rb") as source:
    raw = source.read()
with open(destination, "wb") as target:
    target.write(raw)
PY
    exe="$(readlink "/proc/$pid/exe" 2>/dev/null | sed 's/ (deleted)$//')"
    [ -n "$exe" ] && printf '%s\n' "$exe" > "$exefile"
    return 0
  fi
  [ -s "$envfile" ] && return 0
  echo "$peer: no live pid and no capture — refusing to inflict loss" >&2
  return 5
}

# Record writer, factored out of main (Important-1) so a missing/unreadable
# conductor log can never silently drop the whole JSONL line: both receipt
# values tolerate "null"/empty instead of raising inside float(...).
recovery_write_record() { # <path> <shape> <peer> <survivor> <t_surv> <t_rec> <recovered 0|1> <elapsed_s> <polls> <failing_csv> <labels_json> <rr> <rs> <receipt_scope_rec> <receipt_scope_surv> <zome_verdict>
  # Source identity (F2): the commit these scripts ran from, whether its tracked tree was
  # dirty, and the storage binary's derivation key as its install recorded it
  # (.derivation-elohim-storage.json beside $STORAGE_BIN, which hc-mesh.sh sets when main
  # sources it). The key is the recorded one, not re-derived here; absent -> "unmeasured".
  local src_commit src_dirty bin_id="" bin_why="" bin_rec
  src_commit="$(git -C "$REPO_ROOT" rev-parse HEAD 2>/dev/null)" || src_commit=""
  if [ -z "$src_commit" ]; then
    src_dirty=""
  elif [ -n "$(git -C "$REPO_ROOT" status --porcelain --untracked-files=no 2>/dev/null)" ]; then
    src_dirty=1
  else
    src_dirty=0
  fi
  if [ -z "${STORAGE_BIN:-}" ]; then
    bin_why="STORAGE_BIN unset (hc-mesh.sh not sourced)"
  else
    bin_rec="$(dirname "$STORAGE_BIN")/.derivation-elohim-storage.json"
    if [ ! -f "$bin_rec" ]; then
      bin_why="no derivation record at $bin_rec"
    else
      bin_id="$(python3 -c 'import json,sys;k=json.load(open(sys.argv[1])).get("key");print(k if isinstance(k,str) and k else "")' "$bin_rec" 2>/dev/null)" || bin_id=""
      [ -n "$bin_id" ] || bin_why="derivation record at $bin_rec has no key"
    fi
  fi
  RECOVERY_SRC_COMMIT="$src_commit" RECOVERY_SRC_DIRTY="$src_dirty" \
  RECOVERY_BIN_ID="$bin_id" RECOVERY_BIN_WHY="$bin_why" \
  python3 - "$1" "$2" "$3" "$4" "$5" "$6" "$7" "$8" "$9" "${10}" "${11}" "${12}" "${13}" "${14}" "${15}" "${16}" <<'PY'
import json, sys, datetime, os
p, shape, peer, surv, ts, tr, rec, el, polls, failing, labels, rr, rs, rscope_rec, rscope_surv, zome = sys.argv[1:17]
def numeric_or_none(x):
    xs = (x or "").strip()
    if xs == "" or xs.lower() == "null": return None
    return float(xs)
record = {
    "ts": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "shape": shape, "peer": peer, "survivor": surv,
    "survivors": int(os.environ.get("RECOVERY_SURVIVORS", "1")),
    "transport_survivor": ts, "transport_recovering": tr,
    "recovered": rec == "1", "time_to_recover_s": int(el),
    "polls": int(polls), "failing_legs": [x for x in failing.split(",") if x],
    "labels": json.loads(labels),
    "conductor_receipt_max_s": {"recovering": numeric_or_none(rr), "survivor": numeric_or_none(rs)},
    "conductor_receipt_scope": {"recovering": rscope_rec or "unknown", "survivor": rscope_surv or "unknown"},
    "zome_path": zome or "unknown",
}
src_commit = os.environ.get("RECOVERY_SRC_COMMIT", "")
src_dirty = os.environ.get("RECOVERY_SRC_DIRTY", "")
record["source_commit"] = src_commit or "unmeasured"
record["source_dirty"] = {"1": True, "0": False}.get(src_dirty, "unmeasured")
if not src_commit:
    record["source_unmeasured_reason"] = "git rev-parse HEAD failed at REPO_ROOT"
bin_id = os.environ.get("RECOVERY_BIN_ID", "")
record["binary_identity"] = bin_id or "unmeasured"
if bin_id:
    record["binary_identity_kind"] = "storage derivation key (recorded at install)"
else:
    record["binary_identity_reason"] = os.environ.get("RECOVERY_BIN_WHY", "") or "unknown"
# One open/write, not two separate appends: two calls each do their own
# open()/close() against the same path, so a concurrent recovery run's
# append (this loop is meant to run per-peer, potentially overlapping other
# invocations against the same MESH_DIR) can interleave a record's JSON body
# with its own trailing newline write. Single write == one atomic append.
with open(p, "a") as fh:
    fh.write(json.dumps(record) + "\n")
PY
}

if [ "${RECOVERY_SOURCE_ONLY:-0}" = "1" ]; then return 0 2>/dev/null || exit 0; fi

# ---- main -------------------------------------------------------------------
shape="${1:-}"; peer="${2:-}"; shift 2 2>/dev/null || true
case "$shape" in warm|cold) ;; *) echo "usage: $0 <warm|cold> <recovering-peer> [--label k=v ...]" >&2; exit 2 ;; esac
labels="{}"
while [ $# -gt 0 ]; do
  case "$1" in --label) labels="$(python3 -c 'import json,sys;d=json.loads(sys.argv[1]);k,v=sys.argv[2].split("=",1);d[k]=v;print(json.dumps(d))' "$labels" "$2")"; shift 2 ;;
  *) echo "unknown arg $1" >&2; exit 2 ;; esac
done

set +e
# shellcheck source=hc-mesh.sh
# stdout silenced, stderr preserved (Minor-2): _validate_peer_transports prints
# a MESH_PEER_TRANSPORTS refusal to stderr and returns non-zero WITHOUT raising
# under `set -u` (an undefined-command substitution inside $(...) is not a
# nounset violation) — `2>&1 >/dev/null` would still swallow it (redirection
# order matters: that form dups stdout to the CURRENT stderr target first,
# then redirects stdout to /dev/null, leaving stderr untouched-but-unmerged is
# fine, but the earlier `>/dev/null 2>&1` sent BOTH to /dev/null). The refusal
# used to surface only much later as an unrelated "PEERS: unbound variable".
source "$SCRIPT_DIR/hc-mesh.sh" >/dev/null
set -u
[ -n "${PEERS:-}" ] || { echo "hc-mesh.sh refused to source (see message above)" >&2; exit 2; }
# Refuse BEFORE any kill/wipe if the transport-identity lookup this script
# depends on isn't landed yet. Under `set -u`, an undefined *command* inside
# a `$(...)` substitution is not a `set -u` violation — it prints
# "command not found" to stderr, the substitution captures empty output, and
# execution CONTINUES with t_rec="". That would let the destructive step run
# with a silently-empty transport-identity field instead of stopping.
command -v peer_transport >/dev/null 2>&1 || {
  echo "hc-mesh.sh has no peer_transport (per-peer transport not landed) — refusing to inflict loss" >&2
  exit 5
}
idx=-1; i=0; for n in "${PEERS[@]}"; do [ "$n" = "$peer" ] && idx=$i; i=$((i+1)); done
[ "$idx" -ge 0 ] || { echo "$peer is not in MESH_PEERS=$MESH_PEERS" >&2; exit 2; }
[ "${#PEERS[@]}" -ge 2 ] || { echo "recovery harness needs at least two peers (MESH_PEERS=$MESH_PEERS)" >&2; exit 2; }
# Survivors = every other peer (the fanout family has N of them); the snapshot
# is taken from the FIRST survivor — they are converged with each other by
# construction (the loser is the only one that lost anything).
survivors=(); for n in "${PEERS[@]}"; do [ "$n" != "$peer" ] && survivors+=("$n"); done
survivor="${survivors[0]}"; sidx=-1; i=0; for n in "${PEERS[@]}"; do [ "$n" = "$survivor" ] && sidx=$i; i=$((i+1)); done
rport="$(http_port "$idx")"; sport="$(http_port "$sidx")"
t_surv="$(storage_transport_for "$survivor" "$sport")"; t_rec="$(peer_transport "$peer")"
[ -n "$t_rec" ] || { echo "empty transport for $peer — refusing" >&2; exit 5; }

snap="$(mktemp)"; recovery_snapshot "$sport" > "$snap" || { echo "survivor $survivor:$sport unreadable" >&2; exit 3; }
rlog "shape=$shape peer=$peer survivors=${#survivors[@]} survivor=$survivor rows=$(python3 -c 'import json,sys;print(len(json.load(open(sys.argv[1]))["rows"]))' "$snap") transports survivor=$t_surv recovering=$t_rec"

# Refuse a vacuous measurement BEFORE any kill/wipe (empty survivor -> exit 6,
# no JSONL record — nothing was measured). See recovery_refuse_vacuous above.
recovery_refuse_vacuous "$snap" "$survivor"; vacuous_rc=$?
[ "$vacuous_rc" -eq 0 ] || { rm -f "$snap"; exit "$vacuous_rc"; }

# Capture BEFORE the kill (Critical-2), never after: restart_storage's live
# branch — the one that trusts /proc/<pid>/environ over its own stale-capture
# fallback — is only reachable while the pid is still alive. Refuses (rc 5)
# rather than inflict loss the recovery step has no way to undo.
pid="$(storage_pid_for_port "$rport")"
recovery_capture_peer "$peer" "$pid" || exit 5
[ -n "$pid" ] && { kill "$pid"; for _ in $(seq 1 15); do kill -0 "$pid" 2>/dev/null || break; sleep 1; done; kill -0 "$pid" 2>/dev/null && kill -9 "$pid"; }
wipe=(sync.sled content.db content.db-shm content.db-wal graph.db blobs blobs_iroh cache contest-backoff.json)
[ "$shape" = cold ] && wipe+=(identity.key iroh.key)
for f in "${wipe[@]}"; do rm -rf "${MESH_DIR:?}/$peer/$f"; done
rlog "loss inflicted: $shape wipe of ${#wipe[@]} entries under $MESH_DIR/$peer"

# Restart diagnostics are not discarded (Critical-2): restart_storage's own
# probe_zome_paths verdict ("zome path alive" / "ZOME CALLS ARE DEAD" /
# "inconclusive") is the only signal that distinguishes "serving" from "able
# to anchor" — swallowing it hid the exact failure class this harness exists
# to surface.
restart_log="$MESH_DIR/storage-restart/$peer.restart.log"
MESH_RESTART_APPLY_PROFILE=1 restart_storage "$peer" > "$restart_log" 2>&1
restart_rc=$?
[ "$restart_rc" -ne 0 ] && rlog "restart_storage reported non-zero; polling anyway"
while IFS= read -r rline; do rlog "restart: $rline"; done < <(tail -3 "$restart_log")
zome_verdict="unknown"
zome_line="$(grep -E "^  ${peer}[[:space:]]" "$restart_log" | tail -1)"
case "$zome_line" in
  *"zome path alive"*) zome_verdict="alive" ;;
  *"ZOME CALLS ARE DEAD"*) zome_verdict="dead" ;;
  *inconclusive*) zome_verdict="inconclusive" ;;
esac

t0=$(date +%s); until curl -sf -m 2 "http://localhost:$rport/health" >/dev/null; do sleep 1; [ $(( $(date +%s) - t0 )) -gt 120 ] && { echo "$peer never served /health" >&2; exit 4; }; done
t0=$(date +%s); polls=0; legs=""; recovered=0
while :; do
  legs="$(recovery_predicate "$snap" "$rport")"; rc=$?; polls=$((polls+1)); el=$(( $(date +%s) - t0 ))
  if [ "$rc" -eq 0 ]; then rlog "PASS $legs — elapsed ${el}s"; recovered=1; break; else rlog "FAIL $legs — elapsed ${el}s"; fi
  [ "$el" -ge "$RECOVERY_DEADLINE_SECS" ] && break
  sleep "$RECOVERY_POLL_SECS"
done
failing="$(tr ' ' '\n' <<<"$legs" | grep '=0$' | cut -d= -f1 | paste -sd, -)"
if [ "$recovered" -eq 1 ]; then echo "RECOVERED in ${el}s"; else echo "NOT-RECOVERED after ${el}s ($failing)"; fi
rcpt_rec="$(receipt_max "$peer" "$t0")"; rcpt_surv="$(receipt_max "$survivor" "$t0")"
rcpt_scope_rec="$(receipt_scope_for "$peer")"; rcpt_scope_surv="$(receipt_scope_for "$survivor")"
fmt_receipt() { [ "$1" = "null" ] && echo "none" || echo "${1}s"; }
rlog "conductor receipt latency max during recovery: recovering=$(fmt_receipt "$rcpt_rec") survivor=$(fmt_receipt "$rcpt_surv")"
RECOVERY_SURVIVORS="${#survivors[@]}" recovery_write_record "$(recovery_timeline_path)" "$shape" "$peer" "$survivor" "$t_surv" "$t_rec" "$recovered" "$el" "$polls" "$failing" "$labels" "$rcpt_rec" "$rcpt_surv" "$rcpt_scope_rec" "$rcpt_scope_surv" "$zome_verdict"
rm -f "$snap"
[ "$recovered" -eq 1 ]
