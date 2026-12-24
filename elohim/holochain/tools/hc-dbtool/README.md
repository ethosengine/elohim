# hc-dbtool

A peer has stopped exchanging data. Before restarting anything, check
whether another conductor has recorded a block against its cell.
`hc-dbtool` lets a Holochain 0.7 operator read the reason, identify the
operation behind it and decide whether the block still belongs there.

## First check on the development household

Start at the repository root with the native Rust toolchain, Cargo pool
tools and an existing household. If you need the binary, build it first.

```bash
cd elohim/holochain/tools/hc-dbtool
cargo-pool key
```

Use the absolute `slot_dev` path from that output for `CARGO_TARGET_DIR`.
In the same shell, from the tool directory, run

```bash
RUSTFLAGS="" CARGO_TARGET_DIR="${CARGO_TARGET_DIR:?set the native pool slot}" cargo build
export DBTOOL_BIN="$CARGO_TARGET_DIR/debug/hc-dbtool"
cd ../../../..
./app/elohim-app/scripts/hc-mesh.sh blocks james
```

Substitute the name of the peer whose **local decision** you want to
inspect. The script looks for the tool in the default pool slot and then
on your path. Setting `DBTOOL_BIN` selects the build you just made.

Check the database path and the identity under `THIS CONDUCTOR`.
Under `BLOCKS`, `(none)` means this database has no block rows.
A missing directory or a failed read tells you nothing about blocks.
A block on Jessica’s conductor against James may explain why James
cannot reach her even when his own list is empty.

## Why this exists

Holochain 0.7's `integrate_dht_ops_workflow` blocks the **author's cell** from
`Timestamp::now()` to `Timestamp::max()` when one op that author wrote integrates
as invalid (`CellBlockReason::InvalidOp`). The peer store then drops that agent's
`agent_info` records, and gossip with that agent never starts again.

0.7 ships no way back: no unblock admin call, no unblock HDK host function. One
rejected op per author is enough to partition a household **permanently**, and
from the outside it is indistinguishable from an unreachable peer — the log says
nothing, the peer's storage arc stays null and its completed gossip rounds stay at
zero (both are read from the conductor's `dump_network_metrics`, shown at the end
of "Confirm the peer rejoined").

A household has to be able to see the refusal, read the evidence behind it, and
decide. That is the whole tool.

Two words the output uses: a **warrant** is the DHT record one peer publishes to
accuse an op of being invalid; the **warrantee** is the agent the warrant accuses.
A block cites the warrant. If the warrant itself passed validation the block lands
on the warrantee; if the warrant was rejected it lands on the warrant's own author
(mechanics under "What hash a block actually cites").

"The household mesh" below is this repository's local three-conductor development
network (`app/elohim-app/scripts/hc-mesh.sh`); the tool itself works on any 0.7
conductor's data directory.

## Reading one conductor

For the default development household, James’s directory is
`genesis/local-dev/household-dowell/conductors/james/databases`.
If you changed the mesh root, use the path printed by the script.
For another installation, check the conductor’s configured data root.
The directory must contain `conductor.db`, `db.key` and the relevant
`dht-<dna>.db` files. The tool needs the passphrase for that peer’s
`db.key`. The default applies to the local test fixture only.

The CLI takes a nondefault passphrase as an argument. Arguments can
appear in process listings and shell history. Keep real credentials out
of examples and logs. If your operator’s secret-handling procedure
cannot support this interface, stop here and ask the operator for help.

The three inspection commands open databases read-only. They can run
while the conductor is up. Run these examples from the repository root
in the shell where you set `DBTOOL_BIN`.

```bash
DB=genesis/local-dev/household-dowell/conductors/james/databases
"$DBTOOL_BIN" --databases "$DB" apps
"$DBTOOL_BIN" --databases "$DB" blocks
```

`apps` shows installed roles and their DNA hashes. `blocks` connects a
block to its warrant and the rejected operations. For a closer look,
set `DNA` to the full hash from `apps`. The shortened hashes in this
guide are placeholders.

```bash
"$DBTOOL_BIN" --databases "$DB" rejected --dna "${DNA:?use the full DNA hash}"
```

`ChainOp` means the operation integrated. `LimboChainOp` means it is
still in validation limbo. Look for the accusation in the warrant rows.

## Lifting a block

First correct the writer that produced the invalid operation. In the
first observed incident, a client wrote a `CapGrant` after a chain close.
Another such write could bring the block right back. Use the operation
type, author, sequence and timestamp to identify the writer.

A household decision to lift a block concerns only the matching
`BlockSpan` rows. Source chains, actions, warrants and both kinds of DHT
operation remain intact.

1. Identify the conductor **holding the block** and record the exact
   DNA and agent pair. Check its service configuration before stopping
   anything. Coordinate with the household. The mesh stop command stops
   the whole household. For a single peer, use its own service manager.
2. Stop that conductor gracefully and keep it stopped through the review
   and any approved change. The tool checks for processes holding
   `conductor.db` before opening it. That check cannot prevent a restart
   between the check and the write.
3. Review the `unblock` preview with the exact `--cell` selector. Use
   `<dna>:<agent>` with both full hashes from the block, DNA first.
   Check the syntax with `"$DBTOOL_BIN" unblock --help`. Without
   `--yes` it prints the matching rows and count without deleting them.
   A wildcard selects every blocked agent in that DNA. Stop if the scope
   differs from the household’s decision.
4. Only the operator should confirm a reviewed change. Check the
   reported count and rows. Restore the service with the same identity,
   configuration and credential source. Read `blocks` again to verify
   that the intended rows are gone.

## Confirm the peer rejoined

A cleared row alone cannot show that gossip resumed. Compare the
agent’s storage arc and completed rounds twice, about a minute apart.
An arc can be null before gossip starts. Look for the arc to fill and
the round count for the relevant peer to rise.

Install the repository’s Node dependencies first with `pnpm install`.
The example uses James’s default admin port. Matthew uses 4444 and
Jessica uses 4454 in the default household. For a different configuration
check `admin_interfaces` in `conductor-config.yaml`. Replace the abbreviated
DNA hash before running this from the repository root.

```bash
(cd genesis/a2o && ADMIN=4464 DNA=uhC0k… npx tsx -e '
import { AdminWebsocket, decodeHashFromBase64 } from "@holochain/client";
async function inspectMetrics() {
const a = await AdminWebsocket.connect({ url: new URL(`ws://127.0.0.1:${process.env.ADMIN}`), wsClientOptions: { origin: "elohim" } });
const m = await a.dumpNetworkMetrics({ dna_hash: decodeHashFromBase64(process.env.DNA), include_dht_summary: false });
const s = (typeof m === "string" ? JSON.parse(m) : m)[process.env.DNA];
console.log("local_agents", s.local_agents);
for (const [peer, info] of Object.entries(s.gossip_state_summary.peer_meta)) {
  console.log(peer, "completed_rounds", info.completed_rounds);
}
}
inspectMetrics().then(() => process.exit(0)).catch(error => { console.error(error); process.exit(1); });')
```

## How it reads an encrypted database

`db.key` is base64url-nopad of `nonce[24] || secretbox(key[32])[48] || salt[16]`;
the cipher key is recovered with argon2id over the passphrase and that salt. The
database is then opened with SQLCipher 4 in holochain's exact configuration —
`cipher_salt` supplied out-of-band with `cipher_plaintext_header_size = 32`.

`src/key.rs` is a faithful port of `holochain_data 0.7.0`'s `DbKey`, not a call
into it: `apply_pragmas`, `key_hex` and `salt_hex` are `pub(crate)` upstream and
cannot be reached from outside the crate at all, and `DbKey::load` alone would
drag in `holochain_types`, `holochain_conductor_api`, `sqlx` and a tokio runtime
for forty lines of libsodium. The port is pinned from both sides: a
generate-then-load round trip in `key.rs`, and the live conductor databases that
wrote the real files.

## What hash a block actually cites

`CellBlockReason::InvalidOp` carries the **warrant op's** hash, not the hash of
the rejected chain op that provoked it.
`integrate_dht_ops_workflow.rs:46-65` builds the block from a warrant op's
summary — it pushes `(target, s.op_hash)` where `s` is the *warrant* op, and
which party gets blocked depends on the warrant's own validation status: an
accepted warrant blocks the **warrantee**, a rejected one blocks the **warrant's
author**.

So the cited hash is found under `WARRANTS`, never under `REJECTED OPS`. `blocks`
does that hop for you — it opens the DNA's DHT database, resolves the warrant,
and prints the warrantee, the cause, and the rejected ops that warrantee
authored, so one screen answers "who is refused, by whom, and for what".

## Hash rendering

The DHT tables store the **36-byte core** of a hash (32-byte digest + 4-byte DHT
location) without its 3-byte type prefix — the prefix is implied by the column. A
`BlockSpan` payload, by contrast, decodes to a typed `HoloHash` carrying all 39
bytes. `fmt::hash_b64_kind` re-attaches the column's prefix so both render as the
same `uhCAk…` / `uhCQk…` string the conductor logs use; without it a block cannot
be grepped back to the warrant it cites.
