---
id: ci-fence-scope-2026-12-20
status: Draft
cites: []
---

# When can a sibling green cover a governance change?

**Earlier design decision.** The [18 December design](../docs/superpowers/specs/2026-12-18-fence-scope-per-gate-rule-design.md) records yes on questions 1–6, 8 and 9. Question 7 was ruled on 26 December: the native check is its own command, `epr flow gate-fence`. The [build plan](../docs/superpowers/plans/2026-12-23-fence-scope-build-plan.md) lists the six rulings of that day. What is not ruled is turning the rule on.

At `d831c60040d1`, `governanceChangeAt` still rejects sibling reuse across the push with `governance-class change: <path>`. The J/K/S shadow of that revision read local origin/dev, used a literal import walk and recognized an admitted reader head. The next section describes the shadow that replaced it. A shadow's answers never authorize reuse. Even the proposed rule leaves the ordinary manifest, pin, recipe, selector, red, dirt, grant and derivation checks intact. A refusal means run the selected gate if no other valid evidence survives. An upstream check stays upstream.

## The shadow since 23 December: table version 2

The shadow reads the ruled classes from `gate-fence-scope.json` at the destination tip, never from the
candidate. A table it cannot read, or one of another version, refuses for the whole push. So the push that
lands version 2 meets version 1 at its destination and reads as a refusal.

**The judge is read from outside the push.** Every script here runs from the pushed checkout, so a push could change
the script that judges it. The hook therefore asks the device's landed epr before any gate
(`gate-fence-ask.mjs` runs `epr flow gate-fence`), and hands each gate one file with its digest. A gate believes the file
only when it names the gate's own commit, the pushed branch and its tip, the reader release the sibling read used and the
table's blob at the tip (`gate-fence-answer.mjs`). Then:

- no usable answer reads `unobserved`, with the cause, and no per-gate question is asked. A gate run by hand has none;
- `whole-push` reads `would-refuse` under the step `native-<step>`, with the native cause and paths;
- `judge-unchanged` goes on to the per-gate reading below, and every check of the script stays. Where the two readings
  differ on the merge base, a DEC, verifier or grant path of the table's sections, or the SUB paths, the reading is
  `unobserved` and names the path.

A path that no section of the table names is not in the native answer. The script still classes it by the governance
list and the bootstrap declaration, and refuses the whole push for it. This first ask prints one line when it has no
answer, and never refuses a push. The programs it starts have 10 seconds. The hook ends the whole ask after 11 seconds
and kills it at 12, whatever it waits for. The ask writes to files in the hook's own scratch, and the hook prints its
lines from there, so a program that outlives the ask does not hold the hook either. The answer's file and the release
record are read only when they are regular files, so a pipe in their place holds neither an ask nor a gate. The ask is
made for exactly one pushed branch that exists at the destination. Live reuse reads none of this. The answer, its
digest, the list of branches and the budget's ledger go to the outer runner alone: no recipe and no process of an
attested gate gets them.

**What starts it.** A push that changes a path on the governance list, in DEC or in SUB. Every other push reads
`not applicable` and keeps today's answer: the live per-gate check already compares its changed names with the
gate's joined inventory. So `not applicable` is no evidence for or against the rule.

**Only a push of dev alone, over one range.** The shadow compares from the merge base of the pushed commit and the branch's
tip. Today's fence also compares from the merge base with `origin/dev`. So on a feature branch a first push could change
the judge, and a second one would look clean. After the native answer and before the script's own reading, the step `range`
therefore refuses the push unless both hold:

- the one branch pushed is `refs/heads/dev`. A push of `main`, of another branch, of several branches or of none is
  refused, and so is one that also deletes a branch. Tags and notes beside `dev` do not matter. The hook lists the push's
  branches for this in `GATE_FENCE_REFS`, deletions included. It stops after the second one, because two already say "not
  dev alone" and a long exported list would keep the hook from starting any program. The live fence's list,
  `GATE_PUSH_REFS`, leaves deletions out and is not changed;
- every range that today's fence compared for this push (`governanceRanges` in `gate-evidence.mjs`, the same function) is
  the one the shadow reads. A checkout whose `origin/dev` is behind the forge is refused here. The runner keeps what Git
  told the live decision of each merge base, and the shadow judges those answers. It does not ask for `origin/dev`
  again, because another process may have moved it in between. The merge base with the destination it does ask for
  itself, a second time and with replaced and grafted commits left out, and the recorded answer has to agree. That
  question names two commits by id, so nothing can move its answer. When no sibling is green the live decision compares
  no range, and the reading refuses at the row.

A range that cannot be read is no refusal: the reading is `unobserved` and names the failed read. This includes a missing
`origin/dev`, where today's fence goes on to the local `dev`. The refusal's cause is in the ledger row. For the count,
a refused push was read and admitted nothing, so it does not count. This leaves out every landing on `main`. Live reuse is
not changed by any of this. A push for which there is no usable native answer, as when it moves two branches, still reads
`unobserved` first.

A range that holds a path which is not UTF-8, or the same path twice, is refused before any path is classed.

**Coverage must be complete** at the merge base, the tip, the candidate and the commit that made the row:
both halves of each inventory resolved, each with its digest. A certified path that no class names refuses
in the push's own range, and in the range since the row was made.

**An admission is named `proposed-admit`.** The shadow compares the recipe half of the machinery. Ruling 2 of 26 December
makes that the definition: a gate's own machinery is only the programs its recipe runs. The name stays, because the
shadow lets nothing in: turning the rule on is not ruled.

**Only a finished refusal tries the next row.** The next row is tried when a row is refused by its mint (an absent
commit, the range, the class, the machinery digest) or as an untyped row under crossing code. Every other refusal
ends the reading:

- a read that errors, is cut, is ended by a signal or exits non-zero, a range that cannot be read or that names a
  path twice or not in UTF-8, a failed
  `just --version`, or an inventory that is incomplete at the row's mint ends it as step `read`. This is decided where
  the program is started, so a helper that goes on without the answer cannot hide it. The one exception is exit 1 of
  `epr flow carry admit-verdict`, which is its no;
- the first no from the ordinary reuse checks or from admission ends it under its own step, and so does a typed row
  that is not bound. These readers do not say whether they could read. A no about this workspace's own older green
  counts as one, although live reuse would go on to the sibling.

Signed rows are tried before the others, as live reuse tries them. So the shadow undercounts on purpose, when several
siblings hold a row and when live reuse did not take an own green.

A table that could not be read at the destination is not an absent one: that reading is `unobserved`, and the next
gate asks again.

**One question has one answer in a reading.** The same command with the same arguments is started once, and whoever
asks again is shown that answer. A tree listing or a raw range that is cut or names a path twice is a failed read, and
so is one with an unknown mode, type or change letter, or an object id of another length than 40 or 64. Whether the
fields of a well-formed record agree with each other is not checked. The two halves of an inventory must agree on the
bytes of every path both name.

Today's checks are shown the range the rule read. They see a renamed file under both names, where the live selector sees
the new one. A carried row is refused, because the check that admits one reads inventories the shadow does not watch.
Both only lower the count. Where the live selector asks for the names of a range, a name Git would quote, or more names
than it can read (1 MiB), is a failed read here, because the live selector would see other text or none. A raw range over
16 MiB is a failed read too, as it is for the live check.

Not covered, because the live decision rests on the same ground:

- a program that exits 0 with well-formed but wrong text, such as a rakia selection that leaves a reason out, a damaged
  `just --version`, or two different questions to Git whose answers contradict each other;
- a checkout whose files change while the gate decides, and change back before the second native ask (below). A judge
  file edited after the first ask still reads `judge-unchanged` at every later gate of that push;
- the rows and the key, which are the live decision's own.

So a count of admissions holds only as far as they do.

**A usable green of this workspace's own is no answer about the sibling's row.** When the live decision reused such a
green, the ordinary checks are asked about the sibling's row without it. A local red still refuses the row, and so does
the selector at the row's own commit. An own green that live reuse did not take is left in, so its refusal still counts:
where live accepts it and then refuses it, live runs the gate whatever a sibling holds.

**A typed row that is held is absent**, as it is for live reuse: the native reader does not know its note epoch or
signature scheme. It neither blocks another sibling's green nor stands as one, so a reading with only held rows refuses as
`no uncontested sibling green`. A row that is refused or red still ends the reading, and so does a held row that is red or
whose signed build note is refused.

A reading prepares no Task. Whether a typed row is bound is known only when the live decision has already worked out
this gate's native pair, or for the corpus, whose driver is one file. Otherwise the reading is `unobserved`. A gate that
does not run as a native source-view Task here (`GATE_TASK` or `GATE_SOURCE_VIEW` says so) can bind no typed row, and
that is a refusal, as it is in the live decision.

A reading adds nothing to the record in which an enclosing runner keeps the reads of the device's epr. Two effects on
disk remain, both of the installed programs it starts: brit's launcher refreshes its `.used` file, and epr may create its session lock.

**The landed epr is asked twice.** The first ask compares the judge files on disk once, before gates that can run for an
hour. When the last gate has ended green, and before this device's epr head can land or the lane is claimed, the hook runs
`gate-fence-ask.mjs --confirm`, unless the live rule is armed (below). The hook starts it whenever the first ask left a file, also one that holds only a cause. The
program itself asks the epr again only when the first answer was `judge-unchanged`. It asks the same question, with the
same candidate, destination, branch and reader release, and compares the whole answer:

- `same`: every field is equal;
- `changed`: the first field that differs, with up to three paths. A device head that moved between the asks, or during the
  second one, is `changed: reader.cid`. The release that was checked is the one that is run, never the other one;
- `unobserved`: the check failed or was cut, the first answer's file was altered or removed, the pushed refs are not those of the
  first ask, or HEAD is not the pushed commit. So a push of a commit that is not checked out never counts.

The outcome is one row in the gate-reading ledger, whose step is `fence-confirm:<outcome>:<pairs>` with the commit, the
tip and the branch. It has no gate name and is recorded as skipped, so no reader takes it for a gate's verdict. It names
`fence-scope` as its parent, and the native timing report leaves a row with a parent out of a push's steps, seconds and
last step. It is held to the same limits. It prints one line only when the outcome is not `same` or its row could not be
written, and it never refuses a push.

This closes the case of a judge file that is edited while the gates run and stays edited. What remains:

- a file changed and changed back between the two asks is not seen;
- the comparison runs from the pushed checkout. The landed epr's answer is its own, but an edit of
  `gate-fence-ask.mjs` or `gate-fence-answer.mjs` made to deceive could write `same`. An edit that does not aim at that is
  reported. An armed hook makes the comparison itself;
- the hook decides whether there is a second ask, and Git may take the hook from another checkout than the pushed one
  (`core.hooksPath`). That copy is not compared. An older one there asks only once or not at all, so its pushes do not
  count: the report says that no second native ask confirms them, or names the landing without a fence row;
- nothing is asked after the lane claim, and what Git ignores is not compared, as at the first ask.

**What counts.** A push counts toward CD-fence-scope only if no gate of it reads `unobserved` or step `read`, and only
if every `proposed-admit` of it carries `native=judge-unchanged`: without that word the push's own scripts judged it.
Its native answers must also be confirmed: the ledger must hold exactly one confirmation row of the push, a whole `same`
for the same commit and tip and for `refs/heads/dev`, later than the push's last fence row. No other outcome confirms,
whatever its row lacks. A push without that row does not count, and neither does one from before the second ask existed.
A gate that was refused under the step `range` keeps its whole push from counting, and so do gates that do not all name
one whole range (`T`, `b`, `c`): a fetch between two gates may hide from the second one the range that the first one
saw. An admission must also name the commit of its row, the reader and the reader's source.

Every admission of the push must have been compared with a paid run of its own gate that came out green. One that was
reused or skipped is not tested, and then the push does not count, whatever its other gates did. A green on other bytes
than the key names is no comparison either, and the row reads `skipped`: a suite reports the bytes it tested, and for
every admitted gate the runner looks after the run whether HEAD or a declared input changed. An edit that was made and
taken back is seen in a suite only. A red under an admission makes the push `different`, whatever its bytes.

A fence row that is damaged
(a field that is there twice, is empty or is not encoded as the writer encodes it), or whose answer or result is an
unknown word, is a gate that was not read.

The station asks for landings on `dev`: only the push that landed its commit counts, and each commit counts once. The
hook makes one id for each of its runs and never takes one from its caller. The ledger rows of the push carry it, and
the landing agent writes it to the landing log on a line before the settle line, as `push <id> landed <commit>`.
The shadow compares with the `dev` of the remote named `origin`. For a push to another remote, or to the same one by its
address, the line ends in ` elsewhere`, and the landing does not count. If the report names it, it says `on dev of a
remote not named origin`.
The id is not a field of the settle line, because a reader matches that line from end to end. A line of another worktree may
stand between the two, so a landing is credited to the nearest id before it that names its commit. Each id is taken once,
and no time is compared. A settle line without an id is nobody's. That is one from an older hook, or from `landing-dev.mjs`, which writes the line for a push whose session holds the lane itself. So a landing in a
lane held by hand does not count. A run that holds the same leg twice is two pushes under one id, and never counts.
`landed` in the log means that the forge had the commit when the push had ended. If two pushes of one commit both read
that, the commit still counts once.

The shadow keeps no gate's answer for the next gate, so whoever counts applies this over the ledger rows of the push.
(What it keeps is the destination's fence table, or that there is none it can use.) A `proposed-admit` is evidence for
the definition that ruling 2 made, and counts toward the station. `node genesis/orchestrator/gate-fence-count.mjs`
applies this over the rows this device still holds. It shows each push with its answers per gate and its second native
ask, says why a push does not count, and names a landing that changed governance and is not of a push with a fence row.
While the ledger holds a line that cannot be read, no push counts, because the line may be any gate's answer. It reads
only. The ledger's writer trims the oldest lines and may cut through a push. The lost rows may hold a gate that was not
read, so the push at the head of the ledger does not count unless its rows begin with the hook's first leg. Run it
before old rows go.

**A checkout that replaces or grafts commits refuses**, by the live fence's own check.

**The class of a path**, first match wins:

| Class | What | Effect on the reading |
|---|---|---|
| DEC | module pins and links, by their mode | the whole-push answer |
| `verifier`, `grant` | native code that checks signatures and derivations, or decides grants | the whole-push answer, named apart |
| SUB | the two ruled entries, `eprfs-peer/**` and `peer.rs` | only a bound row can stand: a typed row bound to this gate, or a row whose signed build note is signed by the row's own device |
| DEC | the table's `judge` globs, less its exceptions and the per-gate files | the whole-push answer |
| per gate | the files the table names one by one, and the governed orchestrator tests | the gate's own key and programs decide |
| DEC by default | any other path on the governance list or certified by the bootstrap declaration | the whole-push answer |
| none | generated files, documents, ordinary sources | no fence question; today's checks still apply |

**Two meanings of "machinery" are kept apart.** The bootstrap inventory certifies a carried execution, so
it names every governance file for every gate. Carry uses it whole, unchanged. The shadow asks a different
question, whether this gate runs the file, and only the recipe half (`programs` in
`gateMachineryInventoryAt`) answers it. Before this, every governance file was machinery for every gate and
no per-gate answer could admit.

**A key counts only where it certainly binds the file**: the runner, the compiler gate inputs, the gate's
own recipe programs, its directory, its recipe file, an audited read, or the named suite's view. A step's
source globs do not count, which can refuse a gate that a closer reading would admit.

**What is recorded.** The ledger row refuses unknown fields, so everything is inside its free-text `step`:
`<gate>:fence-scope:<answer>:<paths>:step=…;T=…;b=…;c=…;mint=…;reader=…;source=…;native=…`, each value
percent-encoded. The fields after the paths are always kept. Paths are listed while the whole serialized row
stays under 16 KiB, and `+<count>` stands for the rest; the native reader drops a row over 64 KiB whole. A
reading cut by its budget or by an error is recorded as `unobserved` with its cause. When the gate ends with
no verdict (stopped, interrupted, no slot, envelope refused) the reading is recorded with outcome `skipped`. When the row
cannot be written, one line says so. When the sibling read failed and gave no row, the ledger holds `unobserved`.

**What is printed.** One short line with the answer, and none for `not applicable`, for a failed sibling read, or for a
missing native answer whose cause the hook has printed.
A refusal names a commit or the reader release where that is its reason. The full set of commits, the reader and the signed
note are in the ledger only.

**A signed note under crossing changes.** The shadow answers `proposed admit` for a row whose signed build note is bound
to its device, also where the push changes the code that both devices share (row S below). That is intended: it is step 5
of the live rule's design.

**Its own state.** The reading runs with its own recipe caches and its own budgets, and the live ones are put
back after it. What it reads, cuts or spends is not there for a later gate's decision.

## The live rule: what the hook does

Off by default, and the steward decides whether it is switched on. Since 28 December the pool policy on dev says
`prove`, by the steward's word. `on` is a separate decision.

**It takes two keys.** The pusher sets `GATE_FENCE_SCOPE=on`, and the pool policy at the destination tip has
`fence_scope.mode` as `prove` or `on`. A push cannot turn the second key itself, because the candidate's policy is not
read. The hook arms the rule only when these hold too:

- `GATE_CONFLICTS=on`, for a green taken by this rule must be compared when news arrives, and the push record can be made;
- the push moves `dev`, and the running hook is byte for byte `.husky/pre-push.bash` of the pushed commit, because
  `core.hooksPath` may name another checkout's hook;
- the landed epr answers. `device-epr.mjs` as it stands at the destination finds it, not the checkout's copy, and neither
  `EPR_BIN` nor `PATH` is a second choice.

The rule lets nothing in while this checkout's `origin/dev` is behind the destination: today's fence compares from there
too, and the step `range` then refuses. Nothing updates it before the gates run, so fetch `origin` before a push that should
use the rule.

If one is missing, one line says which, and the shadow reads as before. When the variable is not exactly `on`, nothing of
this is looked at. The push record's first line says `"fence":true` for an armed push. In such a push every gate ends with
one line `done`. It names how the gate ended and its closure, counts the gate's lines before it (`admitted`, `prove`,
`reused`, `asked`, `unread`), and says again whether a read failed. So a line that is lost is seen by its count.

**The hook asks the second time itself.** Bash has read the whole hook before the first gate, while `gate-fence-ask.mjs`
is a file that a gate or a person may change. So the hook keeps the first release's path, its CID and commit, and the
SHA-256 of what the verb printed. After the last gate it runs that same release with the same question. The answer
holds when the bytes are the same and say `judge-unchanged`. A device head that moved meanwhile costs nothing.

This happens only when nothing else refuses the push: no red, no check that failed before the gates, no gate that was not run, no stop.

| The push record, and the second answer | The hook |
|---|---|
| no gate `admitted` or `prove`, and in a proving push no reuse at all | asks nothing: nothing was let in |
| the answer holds, no read failed | the admissions stand |
| `unread`: a read that the rule needs failed, for any gate | runs every gate it let in, in full |
| no second answer, or another one | the same |
| another answer, because a judge file on disk is not the pushed one | stops the push and names the file: restore it and push again |
| `HEAD` is no longer the pushed commit | stops the push: nothing that runs here can speak for that commit |
| the record is gone or about another push, a line of it is not whole, or the lines of a gate do not add up to its one `done` | asks the second time too, and runs every selected gate in full unless the push is stopped as above |

A full run reuses nothing and is read as any gate is: a red refuses, a full slot is NOT RUN, and a stop ends the list.
A green one also has to speak for the pushed commit, whether it is a proof or not. The gate leaves a result for the hook,
which reads it after each run, and `HEAD` once more after the last one:

| The green full run | The push | In a proving push |
|---|---|---|
| it left no result, or its result is not green | stops | `failed` |
| it was of another commit, or `HEAD` or its inputs were not those of the commit afterwards | stops | `failed` |
| it was of the pushed bytes, but had another closure, none, or could not be recorded | goes on | `failed` |
| it was of the pushed bytes and of the proposed closure, and could be recorded | goes on | `match` |

The stop names the gate and the cause, and nothing after it runs. Where the tree was not clean before the run, it says to
commit or remove the files first. A gate without a closure names no inputs, so there the whole tree counts. An attested
gate runs nothing here: it reads the pin of one commit by its id, and its result names that commit and says when `HEAD`
is another one afterwards.

The stop for a judge file was ruled on 27 December: a full run would itself be made by the edited files.

**A proving push** has `prove` at the destination. The hook has read that itself, so each reuse of the push is run in full
afterwards, by whatever rule and whatever the gate knew of the mode. A gate that `GATE_CARRY=on` ran beside the others
is no exception: it ends with its line `done` too. The hook prints one line for each:
`fence proof: match` only after a green full run of the pushed commit and of the very closure that was proposed, with
inputs that stayed as they were; `fence proof: different` when such a run of the pushed bytes was red; and `fence proof: failed` with the cause
for anything else, a red included whose commit, `HEAD` or inputs moved or that left no result. That red refuses the push
like any other. One `different` is a red, and a `failed` proves nothing. Where the record is not whole, no line is
printed.

A `different` does not say which device was wrong. A key holds the inputs of a gate, not how busy the machine is, so a test
that races a clock can be green on one device and red on another under one key, and both are genuine. The first
proving push met this on 29 December: `a_voided_or_expired_grant_signs_nothing` gave itself 3 seconds to record a grant, and
Shem, under load, needed longer. It still counts as `different`. Repair the test so that it no longer depends on the
clock, then prove again; a green taken from a device cannot show such a weakness, only a full run can.

An armed push writes no confirmation row, and a gate that the live rule read says `mode=live` in its row. Either keeps
the push from counting toward CD-fence-scope. A judge file that is changed and
changed back between the two asks is still not seen.

### Before a proving push: is there anything to compare?

Two devices compare only a gate for which both get the same key and whose green the rule may read. Otherwise the gate
runs in full and no `fence proof:` line appears for it. Check these five before the push. None of them runs a gate.

1. **The gate's green is untyped.** The rule never asks beside a typed row, because binding one needs a prepared Task.
   A green `orchestrator` run with `GATE_SOURCE_VIEW=on`, the default, writes a typed row. So `orchestrator` cannot prove
   the rule. That stays so for now: the gate takes about 450 s, and preparing a Task for it is not worth the saving.
2. **No setting makes the gate refuse.** Each name in `LOOKUP_OVERRIDES` (`gate-bootstrap-inventory.mjs`), among them
   `ARK_BIN`, `BIN_STORE`, `EPR_BIN` and `NODE_OPTIONS`, must be unset in the pushing shell. Otherwise the gate says
   `would refuse: incomplete coverage (bootstrap lookup override: <name>)`. The `unresolved` list that
   `bootstrapInventoryAt` returns for the commit must be empty. For a gate that runs cargo that list also names
   `CARGO_TARGET_POOL_FAMILY`. To keep a warm build folder, put the family in the worktree's own record (`detect_family`
   in `pool-lib.sh`) instead of the environment.
   It also names a cargo or rustup setting that the gate would take from the shell, such as `CARGO_BUILD_JOBS`
   (`jenkins-bridge`, 28 December), outside the few that `gate-bootstrap-inventory.json` allows. A gate whose manifest or policy sets that name itself, as `eprfs` does, is not affected.
3. **Both devices have the same key.** `gateKeyMaterial`, called with the environment of `gateChildEnv`, gives the key and
   its parts without a run. For `orchestrator` and `orchestrator-tree` the Node version is a part. For `orchestrator-tree`
   so are the release or version of every tool in `treeEnv.tools` (`suite-reads.json`), and whether each setting marked
   `presence` in `treeEnv.pass` is set. Two devices that each built the same `brit` commit hold two releases, so two keys.
4. **The landed epr answers `judge-unchanged`** for the push (`epr flow gate-fence`).
5. **The push changes no crossing code**, or the roster names the signing key. `epr peer verdicts --project <gate>
   --closure <key> --json` shows the reading of the key as `signerRead`; `unbound-signer` means that no roster row names it.

**Which gates the rule is for.** The long untyped ones. On the push of `d18cd30e` (27 December) today's fence kept these
from a sibling's green for the same key: `elohim-storage` 5,137 s, `eprfs` 3,191 s, `steward-node` 1,843 s, `doorway`
997 s, `jenkins-bridge` 641 s, `eprfs-live-corpus` 443 s, `elohim-ark` 306 s, `k8s-bridge` 218 s and `elohim-epr` 177 s.
That is 3 h 35 min, and it shows what today's fence costs. The rule would have saved none of it on that push, because
the push changed `elohim/eprfs/eprfs-peer/tests/fetch.rs`, which is crossing code (`substrate` in `gate-fence-scope.json`).
Under crossing code a green counts only when the roster names its signing key as the device's own. No device has such a
roster row yet, and `epr actor device signer` stays closed until a release writes `participant-roster/v2`. Until then
the rule can save these gates only on a push that leaves crossing code alone.

On 28 December two proving pushes were stopped before a verdict. The first was refused because `ARK_BIN` was set. The
second could compare nothing: `orchestrator` had equal keys but a typed row, and `orchestrator-tree` had two keys.

## The live rule: what a gate does

In an armed push, a gate that today's fence alone keeps from a sibling's green makes one reading, the same one as the
shadow's. A `proposed admit` lets in that one row, and every other check of today is made again with it. So dirt, a red of
any device, an open conflict or the selector still runs the gate.

- The runner checks for itself what it can: `GATE_FENCE_SCOPE=on`, `GATE_CONFLICTS=on`, the first line of the push record
  for this commit and tip, and the policy at the destination tip. A push record that cannot be read could say that the
  rule is armed. That is a failed read, and the gate lets nothing in by the rule.
- A push that changes the shared judge, or code that checks signatures or grants, takes no sibling's green by any rule,
  today's ordinary one included. The native answer names those paths. Without that answer no sibling's green is taken.
- The gate writes `admitted` with its basis into the push record first. If it cannot, it runs. The basis binds the roster
  as it was before the siblings' rows were read. If the roster has changed since, the gate runs.
- It asks only where the sibling's own run took 60 s or more, and never beside a typed row.
- A reading has 30 s of its own. One that lets nothing in writes `asked` with its time. Once these pass 60 s in a push, no
  more readings are made, and what was let in stands.
- A reading that runs out of time makes its own gate run and no other one, as ruled on 27 December. So does a device head
  that moved after the rows were read.
- A read that failed, or answers that contradict each other, writes `unread`. Then no later gate is let in, and the hook
  runs the earlier ones in full. A failed read of the siblings' rows, a fence that names no path and an admission that
  cannot be read, whatever epr's exit status, count as well. Only a time limit counts as time. If the word cannot be
  written, the gate removes the record, and the hook then runs every gate in full.
- In a proving push each reuse, of an own green too, writes `prove` in place of `reused` or `admitted`, or the gate runs.
  A gate that could not read the mode writes `prove` as well, beside `unread`.

What the gate says and records has `fence-scope (live)` and `mode=live` where the shadow has `fence-scope (shadow)`. Where
the live rule made no reading, the shadow reads as before.

## Late news about a reused green

A record that speaks against a reused green can reach this device after the push. `GATE_CONFLICTS=shadow` or `on`
compares it with what the push knew. The default is `off`, which writes, prints and starts nothing.

- During a push of dev, each gate that reuses a sibling's green writes what it knew into
  `<shared Git folder>/landing/push-record/<run>`: the record, the closure, and what was folded of each sibling. An old
  view refuses nothing.
- A landing under a dev lease that the session itself holds, with no landing intent of its own, writes no `landed`
  line. Its record is taken in once `origin/dev` on this device has the commit; after a day late news fetches dev for it.
- After the landing, `gate-late-news.mjs judge` turns that into a local note, `gate-reuse-basis@1`, and compares one of
  each gate project with the flow log: the one whose commit is nearest to dev's tip, whatever the order of arrival. Two
  commits that lie too deep for the list are compared by ancestry, and where Git gives no answer both count. It also
  starts when a push or a gate run by hand has ended.
- Each reuse gets one word. Silence: nothing speaks against it. `contradicted`: there is a red for the closure, or a
  signed note that says red and that epr has checked. `basis withdrawn`: the device that recorded the green is no longer
  admitted, or the reuse stood on a signed note whose key the roster no longer reads as that device's alone. `unknown`:
  the record is gone or a read failed, which is said once.
- The next push prints what is open. By hand: `GATE_CONFLICTS=shadow node genesis/orchestrator/gate-late-news.mjs show`.
  The last start's own words are in `landing/late-news.log`.
- Only with `on`, a conflict gets one late run. After each judging, `gate-late-news.mjs run` takes the oldest conflict
  that is owed one and runs its gate once at dev's tip, when the device is quiet; the answer counts for every open
  conflict of that gate. There is at most one run in a start. Where this checkout stands at the tip and the tip already
  has a good green under another key, that is the answer and nothing runs.
- A late run that is red is not repeated from here. Each push prints it until a newer green takes its place. Three runs
  that could not be compared, or whose answer could not be written, end it too.
- A late run first writes a note that it begins, for each conflict it is to answer. If that fails, its answer could not be
  written either, and nothing runs. It follows only a judge of the same start that has done its work.
- A late run that is green answers only for the closure it began with. When the inputs moved while it ran, it answers
  nothing and the conflict stays open. Its worktree is removed only when no program of it is known to run.
- The answers are local notes, `gate-conflict-answer@1`. They name the closure that ran. No other device sees them.
- A push looks for conflicts too, before it reuses a green. Where a green's signed note says red, where the flow log or
  late news holds a red of this closure, of this device or one that is withdrawn too, or where a run answered a conflict
  with red under it, no green stands in until the gate has run green here with this very closure. `shadow` only prints
  that the gate would run. Where the answers or the siblings' rows cannot be read, the gate runs.
- A signed note that says red and that epr has checked once stays open until a run answers it, whatever a later read
  returns. Where no answer and no note names it yet, the gate that has it checked writes a note `unknown` for it before
  it runs, so a run that is killed does not take the knowledge along. If that note cannot be written, or recording is
  off, the gate says so and runs all the same. An answer is written after the run as always.
- Two runs of one device can have the same facts to the second. The flow log keeps them in the order in which they came
  and each names its run, so the second is a conflict of its own, and an answer to the first does not answer it. Where
  epr has checked the signed red of one of them, all that carry such a note count.
- The flow log is asked again as the last thing before a green is taken, so a late run that ends while the push waits
  counts. It is read again only when the file has changed: one read of a log of 62 MB took half a second. Only a regular
  file is read, up to the size it had at the start; anything else is a log that cannot be read.
- The answers that one gate or one run writes have 60 s together, and so have the notes that it writes before it begins.
  An answer that is not written leaves its conflict open.
- The state that late news keeps is a copy. When one entry of it cannot be read, all of it is made again from the records
  and the log of late news says so.
- A gate that runs in a push answers the conflicts that were known before it started. It answers none if the checkout
  or its inputs changed meanwhile.
- Another device's red vetoes every green, as before. Only with `on`, and only after a green run here that came after
  the red was known, this device's own green may stand in again. The red still vetoes the green of every other device,
  also when the red's own device is withdrawn or its row is not in the present answer. A signed note that says red is no
  exception. A new red is a new conflict.

It undoes no landing.

What is left open: a verified signed red has no second place to be recorded, so when both its first note and its answer
cannot be written, or the run is killed after the first failed, a later push may not know of it once epr no longer
verifies it.

## Advisory implementation, 20 December

The steward authorized shadow observation through the existing native admission
call. The runner uses the hook destination, the installed peer reader and its
release record, and the candidate and mint inventories. It asks the same reader
for admission after the paid decision. A separate push budget limits these
observations. Set `GATE_FENCE_SCOPE=off` to omit them. The shadow enforces nothing.

Keep Fence-scope as the plan target. Before retiring CD-fence-scope, preserve
its ten-landing comparison requirement. Neither the candidate-hosted classifier
nor the following examples establish readiness to enforce. The lease change
declined in full and the 66m06s landing in backlog row 269 are baselines only.
In particular the EPRFS-only grant could have saved zero seconds on that landing.

For a second-device check run `node --test genesis/orchestrator/gate-fence-scope.test.mjs`
on both devices. Then compare the `fence-scope` ledger rows
for the same push objects, key, reader provenance and sibling rows.
Count only a paid comparison with an actual verdict. A missing or dropped
reading receives no credit. Retain the installed-reader and real-hook proofs
as separate prerequisites for enforcement.

## Decision table for a selected gate

Read each row against a candidate and **one** sibling result. The symbols below expand into the proposed log text prefixed by the project name and `fence-scope (shadow): `. These are review expectations. Since 23 December the shadow uses this wording.

- **D** — `would refuse: shared judge <path>` for all enrolled gates, including edits to classification, key computation, signing decisions, hook or table. Compare both ends using installed code. Take T from push stdin for the actual target. An all-zero tip keeps the whole fence. Compute the merge-base range from objects without grafts or replacements and include submodules. Check shared decision paths even if absent from today's governance list.
- **J** — `would refuse: machinery outside the key <path>` for an unkeyed judge or program in this gate's inventory. For bytes in the key use **K** — `proposed admit (K: <path>)` only with equal key. An obsolete key misses. A changed recipe still faces the ordinary recipe check, including `gate recipe program changed: <path>`. A keyed file cannot exempt a shared judge.
- **S** — crossing changes require a verified typed derivation or a signed build note that binds its row. For ordinary rows expect `would refuse: substrate, legacy row`. **S1** identifies orchestrator's native source view. **S2** identifies a successful clean grant-backed eprfs-live-corpus carry with driver and target counts. See gate-task.mjs, gate-runner.mjs and gate-evidence.mjs (recordEvidence and derivation binding). These are conditional producer paths, with no assertion that a qualifying sibling row exists. A signed Brit note binds a row only when the roster reads the note's signer as one device, and that is the row's own (`signerRead` is `one-device`). The answer then names the note, its signer and the signer's roster row, and the ledger step ends with `note=<CID>`. A signer without a roster row, a contested one, another device's key and this checkout's own key bind nothing: the row stays `substrate, legacy row`. No build-signing key was enrolled when this was written, so no such row is bound. The ordinary eprfs gate and the corpus are separate.
- **U** — `proposed admit (not run or keyed by this gate)` only for a path outside both the key and machinery, with complete inventory and audited path reads. A whole-tree key uses K for covered changes. Missing proof gives `would refuse: incomplete coverage <path>`. Recompute for every changed path, including removals under the destination rules.
- **Run** means outside the reuse list regardless of inventory. **Upstream** means inspect the pin's attestation. Neither reaches a sibling fence or generates a hypothetical admission.

For any possible admission verify the row's minting commit against the candidate. Missing objects give `would refuse: minting commit unavailable <commit>`. Changed decision bytes or machinery digest give `would refuse: row minted under different machinery at <commit>`. Try the next row only past such a refusal. A failed read is step `read`, or `unobserved: <budget | error>` when the whole reading was lost, and it is a refusal for **every gate in the push** under enforcement (§2.2 step 6). The specific §3.4 exception is an absent minting commit, which eliminates only that row. For mixed changes report all affected paths, with shared refusal first, then crossing, then local checks. Never let an admission cancel a refusal.

The snapshot joins loadGateRegistry, pool-policy.json gate_reuse.projects, gateMachineryInventoryAt and execRootExpectation at the revision above. A digest prefix marks a complete execution inventory. A dash marks missing coverage or an upstream check. Of 65 projects, 29 passed the execution check, including all 25 enrolled projects. Four more have coverage without enrollment. The other 33 local projects and three upstream checks are excluded. The recipe is relative to the declared working directory for local justfiles.

| Gate | Recipe | Inventory | Own judge | Recipe edit | Shared | Crossing | Unrelated |
|---|---|---|---|---|---|---|---|
| address-profile-lint | `_gate-address-profile-lint` | — | Run | Run | Run | Run | Run |
| agentic-shift | `_gate-agentic-shift` | — | Run | Run | Run | Run | Run |
| agentic-tools | `_gate-agentic-tools` | — | Run | Run | Run | Run | Run |
| app-lifecycle-contracts | `gate` | — | Run | Run | Run | Run | Run |
| brit | `attested` | — | Upstream | Upstream | Upstream | Upstream | Upstream |
| browser-bridge | `gate` | 56c0ee811a | J/K | J/K | D | S | U/K |
| cargo-bridge | `gate` | eccf86ebd4 | Run | Run | Run | Run | Run |
| cargo-coverage | `_gate-cargo-coverage` | — | Run | Run | Run | Run | Run |
| consent-grant | `_gate-consent-grant` | daff71d046 | J/K | J/K | D | S | U/K |
| constants-sync | `_gate-constants-sync` | — | Run | Run | Run | Run | Run |
| dialogue-stasis | `_gate-dialogue-stasis` | — | Run | Run | Run | Run | Run |
| dna-extern-lints | `_gate-dna-extern-lints` | — | Run | Run | Run | Run | Run |
| domain-types | `_gate-domain-types` | — | Run | Run | Run | Run | Run |
| doorway | `_gate-doorway` | b795c3bda9 | J/K | J/K | D | S | U/K |
| doorway-app | `gate` | — | Run | Run | Run | Run | Run |
| elements-codegen | `_gate-elements-codegen` | — | Run | Run | Run | Run | Run |
| elohim-address | `_gate-elohim-address` | — | Run | Run | Run | Run | Run |
| elohim-app | `gate` | — | Run | Run | Run | Run | Run |
| elohim-ark | `_gate-elohim-ark` | 9c5a4b7351 | J/K | J/K | D | S | U/K |
| elohim-blob-store | `gate` | bad76326c9 | Run | Run | Run | Run | Run |
| elohim-compute | `_gate-elohim-compute` | 17166bdc97 | J/K | J/K | D | S | U/K |
| elohim-epr | `_gate-elohim-epr` | af0368adba | J/K | J/K | D | S | U/K |
| elohim-error | `gate` | 4ba22513d2 | J/K | J/K | D | S | U/K |
| elohim-library | `_gate-elohim-library` | — | Run | Run | Run | Run | Run |
| elohim-live-session | `_gate-elohim-live-session` | 2cbf8b73ed | J/K | J/K | D | S | U/K |
| elohim-placement | `gate` | 3961a06e94 | J/K | J/K | D | S | U/K |
| elohim-sdk | `_gate-elohim-sdk` | — | Run | Run | Run | Run | Run |
| elohim-settings | `gate` | 4ba22513d2 | J/K | J/K | D | S | U/K |
| elohim-storage | `_gate-elohim-storage` | d0fb109624 | J/K | J/K | D | S | U/K |
| elohim-storage-client | `_gate-elohim-storage-client` | 3039efa60e | Run | Run | Run | Run | Run |
| elohim-storybook | `_gate-elohim-storybook` | — | Run | Run | Run | Run | Run |
| epr-app-package | `_gate-epr-app-package` | — | Run | Run | Run | Run | Run |
| epr-storage | `_gate-epr-storage` | — | Run | Run | Run | Run | Run |
| epr-ts | `_gate-epr-ts` | 09a25d5b6f | J/K | J/K | D | S | U/K |
| eprfs | `_gate-eprfs` | d58e9b0b8d | J/K | J/K | D | S | U/K |
| eprfs-live-corpus | `_gate-eprfs-live-corpus` | 9ab91fe80f | J/K | J/K | D | S2 | U/K |
| eprfs-ts | `gate` | — | Run | Run | Run | Run | Run |
| genesis | `gate` | 9f9af8e7d9 | J/K | J/K | D | S | U/K |
| genesis-a2o | `_gate-genesis-a2o` | — | Run | Run | Run | Run | Run |
| gherkin-prepush-lint | `_gate-gherkin-prepush-lint` | — | Run | Run | Run | Run | Run |
| hc-dbtool | `_gate-hc-dbtool` | 67c8477ed8 | J/K | J/K | D | S | U/K |
| host-contract | `gate` | — | Run | Run | Run | Run | Run |
| jenkins-bridge | `gate` | ff8269af67 | J/K | J/K | D | S | U/K |
| k8s-bridge | `gate` | fcfcdb3558 | J/K | J/K | D | S | U/K |
| manifest-hygiene | `_gate-manifest-hygiene` | — | Run | Run | Run | Run | Run |
| memory-ceremony | `_gate-memory-ceremony` | — | Run | Run | Run | Run | Run |
| orchestrator | `gate` | 2fe266044c | J/K | J/K | D | S1 | U/K |
| orchestrator-tree | `gate-tree` | c10f7ee19c | J/K | J/K | D | S | U/K |
| pipeline-list-fresh | `_gate-pipeline-list-fresh` | — | Run | Run | Run | Run | Run |
| rakia | `attested` | — | Upstream | Upstream | Upstream | Upstream | Upstream |
| rakia-codegen | `_gate-rakia-codegen` | — | Run | Run | Run | Run | Run |
| rakia-validate | `_gate-rakia-validate` | — | Run | Run | Run | Run | Run |
| reach-drift | `_gate-reach-drift` | c08a7d0c2d | Run | Run | Run | Run | Run |
| rust-style | `_gate-rust-style` | — | Run | Run | Run | Run | Run |
| rust-style-checker | `_gate-rust-style-checker` | b26a3a5dc5 | J/K | J/K | D | S | U/K |
| schema-codegen | `_gate-schema-codegen` | — | Run | Run | Run | Run | Run |
| schema-dna | `_gate-schema-dna` | 4ed3a40caf | J/K | J/K | D | S | U/K |
| schema-validate | `_gate-schema-validate` | — | Run | Run | Run | Run | Run |
| seam-contracts | `_gate-seam-contracts` | 55f4c6a21a | J/K | J/K | D | S | U/K |
| seam-guidance-contracts | `_gate-seam-guidance-contracts` | — | Run | Run | Run | Run | Run |
| sophia | `attested` | — | Upstream | Upstream | Upstream | Upstream | Upstream |
| steward-node | `_gate-steward-node` | d58d6acbef | J/K | J/K | D | S | U/K |
| storage-client-ts | `gate` | — | Run | Run | Run | Run | Run |
| sweettest-check | `_gate-sweettest-check` | — | Run | Run | Run | Run | Run |
| workspace-bridge | `gate` | a2845ea96b | J/K | J/K | D | S | U/K |

## Adversarial walkthrough

At the snapshot, 280 tests passed across gate-fence-scope, gate-evidence, gate-governance-paths and gate-recipe-key. Another 91 passed across gate-bootstrap-inventory, gate-input-audit and gate-key-moves-read. Reproduce with Node's test runner on those seven .test.mjs files. The examples apply the proposed decisions by hand to those controls. They do not count as shadow landings.

| Attempt | Control exercised | Required outcome |
|---|---|---|
| Candidate deletes its classifier entry and alters the hook | Destination-only table and missing-table tests | D for every enrolled gate. The current governance list omits some design paths including the hook. A future implementation must test DEC before any no-GOV return. |
| Replace the peer reader after a failed local push | Store-release check in shadow | Pin one reader CID for lookup and admission. Even S1/S2 get `would refuse: substrate, reader release <cid> from <commit> not on the destination` unless its source is an ancestor of T. |
| Omit a loader, dependency or pinned manifest | Bootstrap shadowing and missing-store tests, ignored-read mutation fixture | No U. Refuse incomplete coverage for that gate. A stale digest cannot replace an audited inventory. |
| Replay signed bytes for an older input alongside a legacy green | Wrong commit, refused typed row and derivation mismatch tests | `would refuse: substrate, derivation mismatch <commit>` for a stale binding. Preserve signature refusal from the native reader. Never downgrade the rejected row. |
| Change gate-doorway.sh and a peer substrate file together | Program inventory and S classification tests | Assuming the program is an explicit per-gate exception, Doorway fails S on an ordinary row even when K matches. A valid S1 row still needs U or K for the script and the mint check. Adding gate-runner.mjs yields D for both. |
| Omit reader provenance or time out before lookup | Missing reader and failed range controls | `would refuse: substrate, missing reader provenance <cid>` for unknown source. A timeout is unobserved and earns no credit. |

## Independent review and disposition

The reviewer exercised the path classifier and sibling fallback with controlled inputs. The following findings are incorporated. Probe output is in Ethosengine’s ci-six/fence-probes.txt.

1. **Scope gap, ruled on 26 December (ruling 3).** Files that verify signatures and grants are held as strictly as the shared judge. The finding was that today's list matches peer.rs but misses peer/verdict_derivation.rs, whose judge peer.rs calls. The approved crossing list names peer.rs and eprfs-peer/**. A change confined to the judge module escapes it. The live fence's list is unchanged. Since 23 December the shadow holds the verifier as strictly as DEC, names it apart, and has DEC in its trigger. The hook also misses today's list. Ruling 6 already adds .husky/** to DEC. The proposed ordering above resolves the tension with §2.2's governance-only precondition by including DEC in the trigger. Check this explicitly before implementation.
2. **Scope of failure, corrected.** Read failures affect the entire push apart from the missing-commit exception above.
3. **Separate legacy fallback, corrected.** reusableHit accepted a separate legacy green alongside an unbound or held typed result, and rejected signature refusal and red. Under crossing changes reject **every** legacy candidate before fallback. The unbound typed row and the separate legacy row each get their own reason.
4. **Commit equivalence, corrected.** Compare machinery and inputs at both commits. Requiring identical commit IDs would exclude legitimate reuse.
5. **Ruling boundaries, clarified.** All of pool-policy.json remains D. Treat suite-reads.json and gate test modules as per-gate only after proving suite key coverage and excluding shared decision reads. Keep D on uncertainty. A candidate can still remove the call itself. Ruling 8 accepts this residual with a structural call-site test and ledger reconciliation for omitted readings. Neither is an installed hook.

## Evidence required before changing authority

**Accepted limit, to be known before anyone switches the live rule on.** It trusts the person who pushes, their hook and
their `PATH`. The running hook compares itself with the pushed commit, so an edited hook can say that it is the right one,
and a program put first in `PATH` is believed. The rule guards against mistakes and stale state, and not against the pusher.

First demonstrate independent signed results for the expensive gates, including ordinary EPRFS, storage, Doorway and steward-node. Require verifiable result bytes, admitted distinct signer, a signed minting commit, exact method and equivalent candidate inputs and closure (the two commits may differ), and refusal on tampering and missing provenance. Recheck producer and verifier coverage when the registry changes. The corpus path expands the design's one-producer inventory but cannot answer for those gates.

Only after the steward releases the build, run the revised shadow alongside paid execution. The machinery definition is ruled (ruling 2 of 26 December); count ten landings with at least one `proposed-admit` each, report gate total separately, compare every admitted result and fail on any difference. Report dropped reads separately. Require identical readings on Ethosengine and Shem for the same candidate, destination and rows, independent review of the built code and the steward's word to turn the rule on. Fence-scope and CD-fence-scope remain open.
