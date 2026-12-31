# Seed the Genesis learning corpus

Use this guide to check the JSON under `genesis/data/lamad`, write it to
your local stack and verify what arrived. Doorway forwards content to
storage. The conductor provides a separate check on Holochain records.

## Check the data first

Use the repository development environment with Node.js, pnpm, Rust,
`just`, `curl` and the Holochain CLI. Run `pnpm install` once at the
repository root. Stay there for the first run.

```bash
just seed validate
just seed validate local corpora
```

These checks validate the content schema and corpus declarations without
seeding. Fix reported errors before you continue. There is no seed preview.
The seeder ignores `--dry-run` and `--validate-only` and can still write.

## Find your local services

Run `just dev start`. Find the **Doorway**, **Storage** and **Conductor**
rows in the final table. Keep the conductor port marked `admin` separate
from the one marked `app`.

The `local` profile keeps your shell settings. Check for inherited
destinations and credentials before writing. In Bash, this command lists
variable names without revealing their values.

```bash
compgen -e | grep -E '^(DOORWAY_|STORAGE_|HOLOCHAIN_|CONDUCTOR_|PEER_STORAGE_|OPERATOR_STEWARD_|ADMIN_PROXY_|SEED_|SKIP_|FORCE_SEED|HC_PORTS_FILE)'
```

Stop if you cannot account for an override. In particular,
`PEER_STORAGE_URLS`, `OPERATOR_STEWARD_STORAGE_URL` and `ADMIN_PROXY_URL`
can direct later steps elsewhere. Use a clean development shell if you
still have settings for another deployment.

In the shell that will run the seeder, **replace all four example URLs
with the addresses from your table**. The admin port can change. With a
household mesh running, the workspace normally uses Doorway port 8898
and storage port 8095 in place of 8888 and 8090.

```bash
export DOORWAY_URL=http://localhost:8888
export STORAGE_URL=http://localhost:8090
export HOLOCHAIN_ADMIN_URL=ws://localhost:4444
export CONDUCTOR_URLS=ws://localhost:4445
curl -fsS "$DOORWAY_URL/db/stats"
```

Save the starting counts. If the request fails, check the addresses and
permissions before proceeding. The content seeder requires `DOORWAY_URL`.
It uses `HOLOCHAIN_ADMIN_URL` for verification. If startup reported secure
authentication, use the authorized local seeder credentials
(`SEED_DOORWAY_IDENTIFIER` and `SEED_DOORWAY_PASSWORD`) for protected calls.

## Write and verify

The next command **writes** the corpus and runs deployment steps,
including delivery of any declared trust grant.

```bash
just seed apply local
```

Look for `Seeding verified successfully!`, the final item and path counts,
and any later warnings about individual peers. Existing rows count as
success on a repeat run, so the counts may stay the same. A skipped
verification leaves the conductor result unknown.

```bash
curl -fsS "$DOORWAY_URL/db/stats"
just seed stats
```

Compare the HTTP response with the starting counts. `just seed stats`
queries the conductor separately. If the checks disagree or verification
was skipped, run `just seed diagnose` and check the admin connection
before retrying. Check grant delivery separately under
[What the seed run emits](#what-the-seed-run-emits).

## Choose another target or scope

The positional parameters are `action [profile] [scope] [limit] [ids]`.
Choose the destination before you choose the data.

- `local` defaults to the development setup and respects your environment.
- `alpha` targets the shared alpha deployment.
- `mesh` uses the household mesh this host owns. It takes its connection
  settings from `mesh_seed_env` in `app/elohim-app/scripts/hc-mesh.sh`.

Select a scope for a particular part of the corpus. For example,
`just seed validate local deployments` checks deployment data.
`just seed apply alpha humans` **writes** to alpha. The numeric limit
applies to content, as in `just seed apply alpha content 10`.
The alpha profile takes the doorway operator key from `DOORWAY_API_KEY` in your
environment; steps that write to operator routes are refused without it.
The optional comma-separated IDs apply only to `apply content`.

To repair named content locally, leave the limit empty and supply the IDs
in the last position. Replace the example IDs with existing corpus IDs.
This command writes the targeted content and its associated data and
skips the subsequent deployment steps.

```bash
just seed apply local content "" a,b,c
```

## Focused seeder interface

These examples write data. Choose one from `genesis/seeder` after checking the target. Replace the example IDs with your own.

```bash
pnpm exec tsx src/seed.ts --limit 50
pnpm exec tsx src/seed.ts --content-only --ids=a,b,c
pnpm exec tsx src/seed.ts --content-only
pnpm exec tsx src/seed.ts --paths-only
pnpm exec tsx src/seed.ts --force
pnpm exec tsx src/seed.ts --conductor-for=human-adam-firstman
```

Use the same verified connection settings as for the root command.
`src/stats.ts` can read local ports from `elohim/holochain/local-dev/.hc_ports`
when the admin URL is absent. Set the URL explicitly for `src/seed.ts`.
Production seeding belongs to CI.

Snapshot operations remain specialist commands in this package. `restore` and
`clean` are destructive; inspect `snapshot:status` or `snapshot:list` first.

## Data Structure

The seeder expects JSON files in:

```
genesis/data/lamad/
├── corpus.json        # Corpus trust declaration (see below)
├── content/           # Concepts and content nodes
│   ├── *.json
│   └── epic/
│       └── *.json
└── paths/             # Learning paths
    └── *.json
```

## Corpus trust declaration

The Genesis fixtures describe a test network. Checking thousands of
fixture rows one by one can keep a local mesh busy for hours. A steward
can grant a peer permission to verify an entire preproduction corpus
together. The peer still decides how to apply the grant.

The steward records the grant in `corpus.json` at the corpus root. The
seeder checks that file and produces a stakes declaration for the
deployment. This JSON record names the steward, the corpus and the trust
stage. Delivery can succeed on some peers and fail on others.

The same file records the realism rung. It tells you who, if anyone,
signed the actions that the data represents.

| Rung | Means |
|------|-------|
| `0` | Rows written straight into storage. No signature, no agent — the data exists, nobody claims to have done it. |
| `1` | Written on behalf of a persona, attributed but not signed by them. |
| `2` | Signed by a shared or synthetic key rather than the persona's own. |
| `3` | Authored by the persona's **own** conductor as a real signed event. The only rung at which an inter-party agreement, consent act, or identity binding is honest. |

For the rationale, see section 5 of the
[household lattice design](../docs/content/elohim-protocol/architecture/2026-06-04-qahal-epr-household-lattice-design.md).
Here is a declaration for a fixture corpus.

```json
{
  "id": "genesis-lamad",
  "title": "Genesis Lamad Corpus",
  "environment": "preproduction",
  "realism": {
    "rung": 0,
    "why": "Corpus body stays rung 0 forever — replication carries the bytes."
  },
  "trustBootstrap": {
    "stage": "simulacra",
    "grantor": "human-adam-firstman",
    "scope": "genesis-lamad"
  }
}
```

| Field | Required | Meaning |
|-------|----------|---------|
| `id` | yes | Corpus id — also the **scope** the grant applies to |
| `title` | yes | Human-readable corpus label |
| `environment` | yes | Tier: `preproduction` \| `production` |
| `realism.rung` | yes | Realism-ladder rung `0`–`3` |
| `realism.why` | yes | Why this corpus sits at that rung |
| `trustBootstrap.stage` | when granting | `simulacra` \| `bootstrap` \| `coordinated` \| `enforced` |
| `trustBootstrap.grantor` | when granting | The steward granting it (see below) |
| `trustBootstrap.scope` | no (defaults to `id`) | Must equal `id` — a corpus grants only over itself |

**About the grantor.** A grant is always granted *by someone* — never by "the
repository". For the corpora committed here that someone is `human-adam-firstman`,
the fixture persona who stewards the genesis content. If you add a corpus stewarded
by a different persona, name that persona instead; do not copy this value by reflex.

### The four stages

`trustBootstrap.stage` names a **`NetworkStage`** — how much scrutiny a node applies
to content in this scope, from most permissive to strictest:

| Stage | Means |
|-------|-------|
| `simulacra` | Preproduction fixture data. Verification is cheapest; a peer may accept a whole declared corpus at once. Legal **only** under `environment: preproduction`. |
| `bootstrap` | The safe fallback. Structural checks only, no trust assumptions. This is what a node uses when nothing is declared. |
| `coordinated` | Trust mediated by the wider network's coordination. |
| `enforced` | Full enforcement — the real, live setting. |

Certain protections never get cheaper at any stage (family and household messages,
constitutional signatures, counter-evidence); the stage only prices *how hard a node
works to re-verify ordinary content*.

Write the stage lowercase and exact. `"dev"`, `"dev-mode"` and `"staging"` are **not**
vocabulary and are rejected. The stage is never derived from a `DEV_MODE` flag, from
the hostname, or from the fact that the bytes came out of this repository — it is
declared or it does not exist. The variants are defined in
`elohim/elohim-storage/src/trust/stage.rs`.

### The three rules

1. **Declare the grant.** To mint a `simulacra` grant, declare it on the
   corpus and pass validation.
2. **Check existing authority.** Without `corpus.json` or its
   `trustBootstrap` section, this run mints nothing. The runtime falls
   back to `NetworkStage::Bootstrap` only when it has neither a manifest
   nor an environment declaration. If both disagree, the stricter stage wins. See `manifest_resolver.rs` in
   `elohim/elohim-storage/src/trust/`.
3. **Check validation errors.** An unknown stage, a missing grantor or
   `simulacra` in production stops `src/seed.ts`. The separate SQLite
   importer can warn about a failed declaration step and continue.
   A completed content import alone tells you nothing about the grant.

### What the seed run emits

On a successful run over a corpus that declares a grant, the seeder logs:

```
stakes declaration: simulacra for corpus genesis-lamad by human-adam-firstman
```

and writes the stakes declaration to `genesis/seeder/stakes-declaration.json` (a
per-run artifact, not committed; its canonical filename is registered in
`genesis/orchestrator/build-artifacts.json` under `genesis.stakesDeclaration`, which
is where the build pipeline looks for it).

The file records one grant for the corpus. To see who received it, check
the line beginning `stakes manifest seeded on` and the list of failed peers.
Only a content-only run with a nonempty ID list takes the targeted repair exit before this step. Passing `--ids` alone does not do that.

The seeder sends the same declaration to the peers in `PEER_STORAGE_URLS`.
If that list yields no targets, it uses `STORAGE_URL` when available.
Without a target, the file stays local. A peer must allow the write through
`ALLOW_SEED_NETWORK_STAKES`. The request uses `PUT /admin/seed/network-stakes`.
A refusal or an unreachable peer leaves that peer without this update.
Other peers can still receive it.

Success means the peer stored a local, unsigned manifest. It does not
publish the grant to the DHT. The peer tries to refresh its registry
immediately. If that fails, the change may take effect only on reload.
See `seedNetworkStakes` in `src/corpus-trust.ts` and the storage handler
in `elohim/elohim-storage/src/api/seed_network_stakes.rs` from the repository root.

Validate every declaration under `genesis/data/` without seeding anything:

```bash
cd genesis/seeder
pnpm run validate:corpora     # also runs as part of pnpm run validate:all
```

It prints one line per corpus and exits non-zero if any declaration is invalid.
Finding no declarations at all is not an error — absence is the safe path.

### Concept JSON Schema

```json
{
  "id": "unique-concept-id",
  "title": "Display Title",
  "content": "Markdown content...",
  "contentFormat": "markdown",
  "contentType": "concept",
  "description": "Brief description",
  "summary": "Card preview text",
  "tags": ["tag1", "tag2"],
  "relatedNodeIds": ["other-concept-id"],
  "estimatedMinutes": 5,
  "thumbnailUrl": "https://..."
}
```

### Path JSON Schema

```json
{
  "id": "path-id",
  "title": "Learning Path Title",
  "description": "Path description",
  "difficulty": "beginner",
  "estimatedDuration": "2 hours",
  "chapters": [
    {
      "id": "chapter-1",
      "title": "Chapter Title",
      "modules": [
        {
          "id": "module-1",
          "title": "Module Title",
          "sections": [
            {
              "id": "section-1",
              "title": "Section Title",
              "conceptIds": ["concept-1", "concept-2"]
            }
          ]
        }
      ]
    }
  ]
}
```

## Troubleshooting

| Symptom | First check |
| --- | --- |
| `UnknownMessageType` or `Failed to connect to admin WebSocket` | Compare `HOLOCHAIN_ADMIN_URL` with the admin row. The app port serves a different protocol. Check the conductor and, for a remote connection, the gateway. |
| `401 Unauthorized` | Check which route refused the request. Verify the authorized credentials and whether the route requires an administrator. Keep secrets out of logs. |
| `Invalid route` or a refused connection | Check the advertised app port and the gateway's allowed port range. |
