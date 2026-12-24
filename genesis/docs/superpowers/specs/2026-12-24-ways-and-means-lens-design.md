---
title: "Ways and Means: a lens that reads the primitives as one whole"
id: ways-and-means-lens-design
status: Draft
class: process-meta
date: 2026-12-24
steward: human:matthew
context-tier: disclosed
topic:
  - ways-and-means
  - epr-way
  - viable-system-model
  - local-first
serves: [way-reads-true]
graduation-trigger: >-
  `epr way show` reads the landing process and one app on two devices with no network, every line
  opens to a record, and the steward has acted on one reading.
cites: []
---

# Ways and Means: a lens that reads the primitives as one whole

## 0. What was asked

The next-gen CI/CD epic leaves strong primitives: habits, offers, recipes, releases, device
manifests, covenant, gates. Each has its own reader. No reader answers "what is this thing, what does
it promise, and is that true here?" for an app or a process as a whole.

The steward asked for something as cohesive as a helm chart, then ruled its shape (2026-12-24): *"it
might be an ontology that's a fold/lens over the primitives again.. rather than a whole new thing"*,
useful to the epic at once, with a designed path to something other practitioners can use. The
second half is `2026-12-24-ways-and-means-graduation-design.md`.

## 1. The three parts

| Part | What it is | Stored? |
|---|---|---|
| **Primitives** | the records the work already leaves | already are |
| **Way** | an authored list of questions, and which kinds of record may answer each | yes: one small EPR |
| **Reading** | way × scope × this device's records | no; computed each time |

**A scope is a directory.** An app or a process is a directory with its own declarations.
`epr flow context` accepts a file or an address and refuses a directory, so the lens calls the
readers beneath that command rather than its output. An app gets no new file. A plan or an epic spans many
directories, so a reading does not cover one: `epr flow stations --sprint --on <plan>` says how far it has come.

## 2. The Way

`<dir>/.epr-meta/ways/<id>.way.md`: strict frontmatter, then the author's reasons in their own words.

```yaml
wayVersion: 1
id: common-life
speaksFrom: ["epr:elohim-protocol-manifesto"]
questions:
  - { id: for, ask: "What is it for?", from: [purpose, charter] }
  - { id: rest, ask: "What must be left alone?", notOurs: "Held by the elders; ask them." }
```

- A question has either `from` or `notOurs`, never both and never neither.
- `from` names sources from the closed list in §3. A Way holds no query, path or code.
- An unknown source is kept and reads `unread`. An older device can then read a Way that names a newer source.
- An unknown *field*, or another `wayVersion`, is refused: a term nobody reads must not look as if it were
  honoured. So a new field needs a new version, and an older device cannot read that Way at all.
- What a source name means belongs to the reader, not to the Way's address. The JSON output names the reader's version.

## 3. Sources

| Source | Read from |
|---|---|
| `purpose` | the scope's own `.epr-meta` purpose |
| `charter`, `collective`, `steward` | the nearest `collective.json` and its affiliations |
| `offers`, `offer-terms` | offer documents under the scope |
| `needs` | the scope's `build-manifest.json` `dependsOn` |
| `bundles` | the app manifest whose bundle is built from this scope |
| `habits`, `checks` | habit declarations made in the scope |
| `gate` | the nearest gate that covers the scope, gates kept inside it, and their newest recorded runs. When there are none, gates declared elsewhere that take it as an input are named |
| `adoption`, `follow` | this device's own manifest: channels followed, and the release installed |
| `bounds`, `corrections` | declared limits on the scope's habits, and open corrections that name its files, habits or offers. A limit that names nobody to hand a breach to does not answer who hears. A correction's words stay in the ledger, since they can describe a weakness nobody has mended |
| `governance` | the `.epr-meta` rules in force |
| `stations` | named work under the scope's habits |
| `revocation` | withdrawals on record against the scope's offers |
| `local-first` | nothing yet: no record kind says what works alone |

The last row is deliberate. The question matters, no primitive answers it, and the reading says so.

## 4. States

Each line carries a standing, and the question takes a state from its lines.

| Line standing | Meaning |
|---|---|
| `shown` | declared, and this device holds a record of it holding on the files that are here |
| `said` | declared only |
| `contrary` | a recorded run on these files failed, or its own record says it does not hold |

| Question state | When |
|---|---|
| `shown` | there is at least one line, every line is `shown`, and every source could be read |
| `contrary` | some line is `contrary`, whatever stands beside it. These lines are printed first |
| `said` | there is at least one line and none is `contrary`, and some line is `said` or a source could not be read |
| `open` | every source was read and none had a record |
| `unread` | no lines, and at least one source could not be read |
| `n-a` | the Way itself says `notOurs`, with the reason |

A question is as strong as its weakest line, the rule the crate's `Composition::Min` already names. Sources with no
record are listed as gaps even when others answered. There is no total, score or colour for the whole.

**A wider scope's promises do not count as this one's.** An app with no habits sits under a
repository with many. The reading says "nothing here; 14 habits of the wider scope apply" and the
question stays `open`. A promise made elsewhere whose check names this directory is not its own either:
the reading names it, and the question stays `open`. Purpose is treated the same way. Rules, collective and stewards do carry
downward, because that is what they are for, and the line says where they come from.

**A status word is its author's word.** A habit whose file says `green` reads `said`, and so do its checks,
unless every check is exactly a gate that covers this scope and a recorded run of it passed on these files. A
habit whose file says `red` reads `contrary`, and the line says that `red` can mean broken or not proven yet,
because the file does not say which. Its checks still read `said`: nobody here saw them fail.

**A run speaks for the bytes it judged.** For a gate, the reader compares the newest recorded runs with what is
here. If one judged exactly this, it speaks: `shown` if it passed, `contrary` if it failed. Otherwise the newest
run is `said`, with what changed since. Two things are compared: the scope's own files, new ones nobody has
committed included, and the other files the gate declares as inputs. When an older run is the one that judged
them, a newer run that ended differently is told on the same line. Files git is told to ignore, the toolchain and
anything a gate reads without declaring it are not compared, so the line names what it compared. It also says
when the run judged a version this checkout is not built on.

**A promise is kept or broken where it was made.** Read from a wider directory, a promise is still compared with
the directory that declares it, so a failure does not fade with distance.

**A repository kept inside this one** has promises, gates and offers of its own, which this reader does not look
at. Those sources read `unread` there.

### Whose word a line rests on

**The root is the network, not the device.** The steward's ruling (2026-12-24): a device's attestation is
*"a hard claim about itself but it's not where sovereignty philosophically is rooted here, because the
well-tended network of stewards is the place from which that's afforded."* Standing is given to a
device, a person's key or a Way by people who tend a network together, and they can restore it when a
device is lost. A signature proves who spoke. It does not make what they said stand.

So each line carries a second fact beside its standing:

| `word` | Meaning |
|---|---|
| `own` | the word of whoever made the record: this device, its author, a single signer |
| `tended` | a steward other than its author has vouched for it, on record, and has not withdrawn |

A flow record carries no signature, so `tended` is a name on this device's own record. An offer's line says its
approval is unsigned and gives the approval's address. Stewards' own lines stay `own`, with the sponsor as author.

**Devices are not stewards.** A steward is a person or agent who holds a trust and answers for it to the
community that gave it. A device is one of the things they act through. So a voucher in the fold is a
participant and a key is refused there by type: ten devices agreeing is ten copies of one word. A
device's own facts (what it follows, what it runs) are printed as "this device", and never under
"who tends it".

A question rests on `tended` only when every line does. Evidence and standing stay separate: a check that
passed on one device is `shown` on that device's `own` word, and the reading says both. A fixture steward's
approval is printed as a fixture's. The reading's first line says what it is: what this device can
see, not what the network holds.

## 5. Commands

```
epr way show <dir> [--way <id|file>] [--json]
epr way check <file.way.md | signed file>
epr way sign <file.way.md>
epr way diff <dir> [--json]
```

`show` uses the nearest Way unless told otherwise. `check` validates a Way and names unknown sources.
`diff` compares what a scope declares with what this device follows and has installed, and prints the
`epr device follow …` line a person could run. It does not run it. These three are reads, and
their exit code means "could it be read", not "is it good".

`sign` is the one that writes. It signs the author's exact file with this device's key and keeps the result
beside the device's own records, reaching nobody. It never makes a key in order to sign.

All of them take `--root <checkout>` and `--ledger <checkout>`. The files come from the first. Runs, notes and
affiliations are kept in one checkout's untracked ledger, so from a second worktree they come from
the main one, and the reading prints which. If the two checkouts hold different versions of the collective, its
stewards read `unread`.

A Way nearer the scope is read before one of the same name further up. The reading prints the path of the Way it
used and names any it eclipsed, and a Way's own words are printed as its author's.

## 6. Local-first reading

Local-first says where the hands work. It does not say where authority begins. Alone, a person can
read, draft and sign. Alone, nobody can give their own work standing, and that is not a gap in the
design: it is the part that belongs to others.

- **Alone, key on the device:** everything here works, signing a Way included.
- **Alone, key held by a doorway:** reading, drafting and checking work. Signing waits for the doorway,
  and the person is told the Way is not saved to their account.
- **Alone, no key:** reads any published Way the device holds. Nothing is kept past the visit.
- **Working version:** the author's alone, a file in their tree. Signing fixes a version.
- **Each kind of state:** the reading is shown here and not kept; the draft is working; the signed
  Way is published at `private`.
- **Arrivals:** another own device adds its evidence and learns nothing new, being the same person.
  Another person can add a Way of their own and learns only what they were sent. A doorway adds
  reach and can see what passes through it. Without any of them, reading still works.
- **Shown to the person:** the age of evidence where its record carries one; `unread` with a reason.
- **Refusals:** no step begins with a request to a host.
- **Stands as is:** the flow ledger, habit register and device manifest, each in its own home.

Back-fill check. (1) With every doorway deleted, the person's device runs all of §5. (2) Closed
mid-change with no network, the draft is the file on disk. (3) The first thing that waits on someone
else is a Steward's approval for a collective to take a Way up; the signed Way is ready before that.

## 7. P2P design gate

### Entity: Reading
- **Classification:** Ephemeral (C). Delete it and it is rebuilt from local records.
- **Justification:** it repeats what other records say and adds no fact.
- **Network stakes:** the same at every stage. Nothing about it is priceable.
- **Address, transport, zome, projection, route:** none. It is not stored, sent or served.
- **SDO/RWA test:** the worst holder of many readings could map who takes part in what. So a reading
  stays on the device, shows nothing its reader could not already open, and has no upload path
  (boundaries 2 and 6).

### Entity: Way
- **Classification:** not published in this slice: a working version in the author's tree, then a
  signed EPR at `private`. Published for others it is Notarized (A).
- **Justification:** once people rely on a Way, a silent change to its questions would mislead them.
- **Standing:** a signed Way is `proposed`. It becomes active for a collective when a Steward who did
  not write it approves, and stops when one withdraws. No signature, key or device confers that.
  Nothing new is needed for it: an offer can name the signed Way's address, and an offer already
  stands or falls by exactly that rule. Taking a Way up is a later step (graduation design, step 3).
- **Head-plane cost:** none in this slice. Published: about 10 at seed, low hundreds in a year, under
  the 500 line.
- **Network stakes:** all four stages. Signature and address checks are floor-protected.
- **Address strategy:** content-derived. Declaration CID (what it says) and signed EPR CID (who
  published it) are separate. Which version applies is declared by whoever uses it, not the newest.
- **Transport affinity:** `auto`; a Way is a few kilobytes.
- **Source of truth:** the author's file, then the signed EPR; the DHT from the published step on.
- **Integrity zome:** `content_store_integrity`, existing content entry. DNA-hash-NEUTRAL.
- **Coordinator:** the existing content create function; it returns an entry hash. No new function.
- **Projections:** the existing content projection. Automerge tier: `unresolved — reach vocabulary in
  declared drift`.
- **Route:** none added.
- **Anti-pattern check:** no table, no invented identifier, no stored verdict.
- **SDO/RWA test:** a Way names questions, not people. The risk is one Way becoming compulsory. A Way
  cannot gate anything, and none is above another.

### The decision point: `way::read`
Pure predicate. C0 answered (device-local); C1 n-a (elects nothing); C2 n-a (moves no state); C3 answered
(no waits); C4 answered (`open` is not `unread`); C5 answered (a reading grants nothing, and a device's own word is never shown as tended; the record of a voucher is itself unsigned, and says so); C6a answered
(one pass over supplied evidence); C6b answered (pure); C7 answered (unknown source reads `unread`);
C8 answered (every line names its record); C9 n-a; C10 answered (`wayVersion`, unknown field refused);
C11 n-a; C12 n-a (it decides no access: a reader sees what this device can already open, and reach is enforced where
records are fetched); C13 n-a; C14 answered (gaps are listed).

## 8. Gradient reading

- Both ends are the same person on one device, so the lens repeats a recorded verdict and its source and
  does not re-run the check. Repeating it adds no standing: the line keeps the word it came with.
- Bytes: a Way travels at its own reach. Naming a scope in a reading reveals what is worked on there,
  which is why the reading does not travel.
- Cost: one pass over the ledger and the tree's declarations. Measured against `epr flow context`.

## 9. The EPR form

`EprKind::Content` with schema key `way@1`, as `elohim/ark/core/src/candidate.rs` does for release
candidates. `Content` requires all three coupling legs, and all are derived: knowledge from the
questions, value from the sources it reads, governance from the collective it sits in, whose stewards are
plural and on record. The signer is named as the signer and not as the steward.
Its own `EprKind` is a recorded question (backlog `ways-and-means-graduation`), not a plan.

Storage ingest checks only the shape of a signature, so the reader verifies key, address, signer, payload and
the two couplings it can derive. The governance coupling is checked for presence only.

## 10. What this leaves alone

No change to hooks, gate scripts, carry, release adoption or device follow. No new gate or required
step. Deleting `epr way` breaks nothing.

One fact with no home is given one: an app's slug, bundle kinds and mount exist only as a list in the
root `Jenkinsfile`. They move into the app manifest's `bundles`, and a test refuses disagreement with
the Jenkinsfile until an app build that happens anyway can drop the copy. That move lands by itself: it
touches the app schema, so it selects many more gates than the lens, and an Edge build with its fleet roll. Until it lands, `bundles` reads `open`.

## 11. When to stop

If most questions read `open` on both real scopes, the primitives need work and a lens will not help.
