---
name: prose-review
description: Use when drafting or revising a document, reviewing sentence complexity, or responding to Mishpat readability findings. Choose the editorial recipe by the reader’s task. Use memory-ceremony for memory decisions.
metadata:
  runtime: antigravity
  sourceRuntime: elohim-agent
  master: package
  sourcePath: .epr-meta/elohim/packages/skills/prose-review.json
  packageKind: SkillPackage
governance: "epr:elohim-agent/skills/prose-review"
---

# Prose review

Can the intended reader understand the passage on the first read and still rely on the same promise? Sometimes the clearest version uses more words.

## Start with the reader

Before drafting, name the reader, what they should understand or do, and one thing the wording must preserve. For a rewrite, read the whole document and identify where the reader stumbled. Keep a passage that already works. Keep a mechanical fix small. Follow the directory’s review requirements in every case.

Choose by passage. If a guide makes a promise about a right, check the authority for that promise even when the surrounding pages are instructions.

| What the reader needs | Who leads and what to preserve | Question for the second pass |
| --- | --- | --- |
| Apply a constitution, policy or succession rule | Librarian verifies authority, conditions and exceptions. Storyteller distinguishes obligations, commentary and open decisions. | Who may act, under what conditions, and what remains undecided? |
| Follow an argument or manifesto | Storyteller protects the human stakes and the reason one claim follows another. Scribe gives each turn room. A literary voice can help here. Keep a distinctive refrain. | What experience or premise leads to the conclusion? |
| Follow an epic | Storyteller keeps the person’s choices, interruptions and consequences in order. Cartographer checks what is possible today. | What changed for the person, and what choice did they have? |
| Understand a letter or confession | Storyteller names speaker, recipient and relationship. Librarian checks what was offered, admitted or left uncertain. Keep the speaker’s voice. | What would the recipient reasonably rely on? |
| Understand a scenario | Cartographer maps trigger, observable outcome and distinct mechanisms. Scribe gives the person a complete thought before explaining the machinery. Edit only the narrative. Preserve tags, titles, comments, steps, tables and indentation. | What happens automatically, what must someone do, and which outcomes still await implementation? |
| Follow a technical guide or README | Librarian checks names and commands. Cartographer checks prerequisites, order and failure paths. Keep examples exact and close to the step they explain. | What would you try first and how would you know it worked? |
| Read a post, news item, verdict or chronicle | Librarian checks dates, attribution and scope. Separate observation, interpretation and next steps. Keep the uncertainty people had at the time. | What happened, what is inferred and what still needs checking? |

## Give the writer the limits

For ordinary work use one writer and a fresh reader. For a material rewrite, contested claim or public commitment, keep one Storyteller with the document from the opening brief through review. The same steward can do the Librarian and Cartographer checks. Bring in a separate specialist for a disputed source or a consequence beyond the document. Reuse verified evidence across a batch. Decide each passage separately.

The steward gives the Scribe a short brief with the reader’s job, the supporting passage, what it leaves open and one plausible misreading. Leave sentence construction to the Scribe. Before asking for clarification, check that the source actually supplies the answer. A rule that more witnesses are needed does not tell us which people qualify. Keep that question open.

At a section break, check transitions and ask whether the actor, promise or degree of certainty changed. Keep quotes, identifiers, links, code and executable examples intact. If a clause interrupts the thought, try giving it a sentence of its own. Preserve the voice the reader came for.

## Keep two readings separate

1. Give a fresh Blind reader **only the document and the applicable review profile**. Use the directory’s profile when specified. Otherwise use `a2o-story` for features, `manifesto-epic` for vision narratives, `experience-story` for a lived moment, `readme` for READMEs and `general` for other prose. Keep source notes, earlier drafts, scores and desired answers away from the reader. Record the unaided paraphrase, first stumble and words worth keeping. Distinguish correctness, interpretability and preference.
2. After recording that account, the steward or dispatcher compares it with the source and the question in the table. Send a concrete discrepancy back to the same Scribe. Recheck changed text with a new reader. A separate reviewer checks consequential edits against the original and its context. A writer or negotiating steward cannot supply that independent check.

Follow any required blind-reader loop. When the evidence runs out, keep the original and bring the author the exact unresolved choice. For new work, flag the gap. The human author judges the final wording. Report what was actually reviewed and any missing independent read.

## Where Mishpat stops

Use the existing directory policy. From the repository root, with a repository-relative path, run `epr govern --path "$file" --content-file "$file"` and inspect all verdicts. A readability finding suggests where to look. It cannot establish poor writing, select a winner or authorize a rewrite. Never edit just to lower a score. For a sweep, review candidate passages in context before applying any authorized changes.

For a memory concern, use `memory-ceremony` unchanged. Its Librarian, Historian, Cartographer and Storyteller own the evidence, history, consequences and disposition. Keep each decision usable with its own evidence and limits. The Scribe may help express a specific passage. A prose review cannot replace either the independent diff review or the downstream implementation read.

## Recipe V2 for public prose

Freeze the complete incumbent with metadata and record its revision or digest. Keep earlier sources that explain obligations. Give the writer the whole work and the reader’s task without ratings. For a sweep refresh the inventory, scan every README, read every manifesto and epic, inspect consequential instructions at every score and sample lower scores throughout. Work in bounded batches. Record versions, objections, decisions and the next step. Pause a class when the same failure recurs.

* For a manifesto keep one Storyteller throughout. Ask an independent Scribe to try three difficult turns, then write one edition around a reader’s decision. Return it to the Storyteller. Where does a person learn the cost of saying yes? What applies today? Who can reverse a decision?
* For an epic one writer follows each choice and consequence, including the experience of declining. Ask the Cartographer about changes that affect implementation.
* For a README keep edits local. Check prerequisites, first safe action, failure path and proof against the implementation. Trace an operational claim from the command parser through the caller to the code that reads or writes. A comment can outlive the behavior it describes. Verify what a preview still contacts, which files change and what a successful exit actually proves. For a portrait distinguish the person deciding from those who help.

### Review recurring themes

Before freezing the draft, read across sections for claims that return in different words. For each recurrence, name the earlier passage and ask what the reader gains here.

* **Reinforcement** gives a refrain its force or puts a necessary warning beside a choice. Preserve it. A reader who follows a section link may need that warning even if it appears in the introduction.
* **Progression** adds a reason, example, consequence, exception or new action. Keep the new information and make the connection clear. A principle in the opening can become a test a contributor runs later.
* **Redundancy** explains the same point again for the same purpose. Give the full explanation one home where readers need it. At the other occurrence, remove the repetition or link to that section.

Only redundancy calls for consolidation. Compare the passages before cutting. Check who acts, what they may do, what works today and which conditions or limits apply. Preserve local context for readers entering midway. Record consequential decisions and both locations in the existing review notes. Have the independent reviewer check that each removed detail survives and each link lands where promised. Repeated words alone cannot settle this judgment.

### Check technical currency

When prose tells someone what works, date the review and identify the revision and environment. Check the opening, examples, setup steps, status tables and repository map together. Follow a command or request to the code that handles it. Look for newer evidence and for conditions that change the outcome, including feature switches, operating modes and fallback paths.

| Claim | Evidence to look for |
| --- | --- |
| Designed | A decision or specification describes the intended behavior. |
| Implemented | The relevant code exists. Check whether the caller reaches it and under which settings. |
| Tested | A dated result shows what ran and passed. Name the environment, substitutes and any manual steps. |
| Deployed | A release record or observation identifies the target and what actually reached it. Check availability separately when the reader depends on it. |

These claims can overlap. A responding homepage tells you nothing about whether a transfer completed. Give each claim the narrowest wording the evidence supports. If you cannot verify a current claim, date the last observation or say what remains unknown. Keep earlier results attached to their original dates.

Record the source, date or revision, limits and unresolved disagreements in the existing review notes. Link consequential claims to evidence the reader can inspect. Recheck commands, version numbers, dated headings and incoming links before adoption. Ask the independent reviewer to flag any stronger claim than the evidence warrants.

### Compare complete editions

An independent source reviewer compares the full proposal and original. Collect objections for one repair round. Recheck before freezing the reading copies. Use the isolated first reading above. Hold material misunderstandings for the author.

Give another fresh reader complete anonymous editions in shuffled order. Before opening the key record preference, ease from 1 to 5 for each edition, reasons and the strongest counterargument. Stop on a tie or loss. Only after a strict win ask a different reader to compare the same bytes in reverse order. Both must prefer the draft without losing ease. Equal ease needs a concrete improvement to the reader’s task. Otherwise keep the incumbent. For new work record the missing comparator. Never transfer ballots to a changed draft.

## Before merge

An independent Librarian reviews the entire diff from the merge base through the final candidate, including downstream edits and earlier sources where available. The writer and negotiating Storyteller cannot sign off. Ask the Cartographer to trace implementation consequences. Inspect exceptions, consent, causal steps, examples, qualifications and constraints.

Record each material change with its source passage, disposition, evidence and reviewer.

* **Preserved** — point to where the reader can still learn it.
* **Safely condensed** — explain why the shorter passage loses no obligation or insight.
* **Relocated** — follow the governed reference and verify the section. Show where the detail and its reason survive. Give an independent implementer only the destination and linked story. Check what they would build and why.
* **Missing** — restore the meaning or document it at an appropriate destination and repeat review.
* **Contested** — retain the existing wording and take the precise disagreement to the author.

Keep rights, risks, commitments and conditions for consent in public view. A spec can explain constraints and tradeoffs, a plan can order dependencies, and a scenario can show observable consequences. Distinguish an example from a requirement and a proposal from an accepted decision. Use existing documents first. Seal governed citations with EPR and check section links separately. Recheck the final diff after repairs. Missing evidence, broken destinations and unresolved losses block the affected change. Automated checks can confirm evidence and references. The Librarian judges meaning.
