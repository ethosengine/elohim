---
id: "backlog-founding-documents-open-blanks"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "The blanks and unverified claims in the manifesto, constitution and governance epic, each with evidence and wording the steward could accept"
slug: "founding-documents-open-blanks"
written: "2026-12-31"
author: "claude (frontend sweep, operator-directed)"
status: "proposed"
priority: "medium"
area: "canon"
domain: "protocol"
relatedNodeIds:
  - "backlog-reading-list-what-the-blanks-taught"
cites:
  - genesis/docs/content/elohim-protocol/manifesto.md
  - genesis/docs/content/elohim-protocol/constitution.md
  - genesis/docs/content/elohim-protocol/governance/epic.md
tags: [canon, manifesto, constitution, evidence, steward-decision]
---

> Proposals only. None of the three documents was changed. The rulings belong to the steward and, for
> the community layers, to the people each layer binds.

# Gaps in the founding documents

Read for this account: `governance/epic.md`, `constitution.md` and `manifesto.md`, the companion documents they rest on, and the code that carries (or does not yet carry) what they promise. None of the three documents was edited. Paths starting with a document name are under `genesis/docs/content/elohim-protocol/`; the rest are from the repository root.

Each entry says what kind of gap it is, what we found, and wording that could go in as it stands. "Opened" means the source itself was read. Where a publisher refused us or only a search summary was seen, that is said.

## What we learned, in short

1. **Three claims in the manifesto do not survive the evidence as written.** Loneliness is higher in poor countries than in rich ones. Trust between strangers rises with national income. Depression is highest in no single income group. The section called "The Flourishing Inversion" needs a new argument, and the evidence offers a good one.
2. **"Double what any other country pays" is wrong by a definite amount.** The United States pays nearly double the average of comparable countries, and about one and a half times what the next highest pays.
3. **There is no turning point at 10 to 15 million dollars in the evidence we found.** The one survey of very wealthy Americans that measured this found a steady slope. That fits the protocol's own idea of rising friction better than a fixed line does.
4. **The German claims are true but narrower than they sound.** Half the seats is the law for companies above 2,000 employees, the owners' side can break a tie, and in 2025 only 57 per cent of the companies that size had such a board.
5. **The constitution's two blanks cannot be filled by finding a fact.** They are decisions. The canon already rules out several answers, and the code has no way yet to carry any of them out.
6. **Today the global text an agent reads is compiled into the program.** Whoever ships the software sets it. Until a ratification exists, that is the honest description of who ratifies.

---

# Part A. Decisions that belong to people

## A1. How the global layer is ratified

**Where:** `constitution.md:201`, "Ratified: [consensus mechanism TBD]". Appendix C, question 6 already asks it openly.
**Kind:** needs a ruling. This account does not answer it.

**What the canon already implies**

- Every layer must meet five tests: genuine deliberation, protection for minorities, a visible process, reversibility, and enough time (`constitution.md`, Part VI).
- The people a decision binds must be represented by a fair draw. A decision with planetary reach needs a council that represents "the global diversity of humanity" (`governance-layers-architecture.md:126`). The size of the turnout does not count, nor does the standing of whoever attends.
- People wrote the deepest commitments and keep the power to amend them, by "an extraordinary agreement of the human floor as a whole" (`values-forward.md:210`).

**What it rules out**

- *Ratification by the agents alone.* Part VI says they do not author constitutional text unilaterally. The current rule, "elohim consensus across all scales", would have agents approving the text they themselves run under.
- *Ratification by the founder, or by an online vote of whoever turns up.*
- *Votes weighted by holdings.* `values-forward.md:202` rejects this by name.

**What the software does today**

- People can make a signed proposal and vote on it. Each voter's latest vote counts once (`elohim/holochain/dna/elohim/zomes/content_store/src/governance_action.rs`, `elohim/elohim-storage/src/db/governance_action_tally.rs`).
- There are ten kinds of proposal. None is "ratify" or "amend a constitution" (`elohim/holochain/dna/elohim/zomes/content_store_integrity/src/generated_attestation_kinds.rs:35`). The nearest is `ratify-limit-gradient`, which sets one economic limit.
- The count is too simple for this purpose. It passes when approvals reach a fixed number. It ignores a percentage threshold, gives no weight to votes against, and still counts votes that arrive after closing (`governance_action_tally.rs`, `derive_status`). The check on a proposal requires the threshold to be a number but does not refuse zero, and by our reading zero would pass with no votes. "Who may vote" is stored, and we found nothing that enforces it.
- The mishpat module, which holds formal governance records, keeps commitments that cannot be edited afterwards and case precedents with a "constitutional" grade. It has no constitution record (`elohim/holochain/dna/mishpat/zomes/mishpat_integrity/src/lib.rs`).
- Software upgrades do carry a constitution reference. A peer refuses an upgrade path whose list of signers was formed under a different constitution (`elohim/elohim-storage/src/services/release_adoption/verify.rs:1264`). When no reference is declared, the check is skipped and logged. The default number of signatures needed is one (`mishpat/src/commitments.rs`, `validate_lineage_signatures`).

**The choices left**

1. **Two keys.** Agents across the scales endorse the text and a council drawn by lot from the whole of humanity ratifies it. Neither can do it alone. This is closest to "second key" and to Stance II.2. It needs a fair worldwide draw, which nobody has built.
2. **Convergence, then a council.** Communities ratify their own layers first. What they turn out to share becomes the global text, and a drawn council confirms it. This follows the order in Part VI. It is slow, and early communities would shape the result (Appendix C, question 4).
3. **Stay a draft on purpose.** Name the conditions that must exist before anyone may ratify, such as a number of communities on different continents. Until then the text binds as a published starting point.

These can be combined. The third is compatible with either of the others and costs nothing to adopt now.

**Wording that decides nothing and could go in today**

> `# Ratified: not yet. This text is a draft. How it is ratified is open (Appendix C, question 6).`

## A2. How long a global deliberation lasts

**Where:** `constitution.md:300`, "Deliberation period of no less than [TBD: years]". Appendix C, question 3.
**Kind:** needs a ruling. The unit, years, is already settled by the text.

**What the canon already implies**

- The governance epic imagines a convention every seven years and a review halfway, at three and a half (`governance/epic.md:928` and Issue 4 of the 2032 convention).
- Council members serve at most six months (`governance-layers-architecture.md`, Constitutional Councils). Any period measured in years outlasts every council that touches it. The people who open an amendment cannot be the people who close it. That is a real protection, and nobody has written it down.
- The code describes one class of principle as needing "multi-generational consensus" and another as "supermajority + time delay" (`elohim/constitution/src/types.rs:156`). Consent and subsidiarity are in the first class. These are labels. Nothing measures the time.

**What it rules out**

- Anything under two years, since the text says "years".
- Any emergency shortcut. Article V says so directly. The 48-hour emergency sessions in `governance/constitutional_council_member/README.md` can decide a case, but cannot amend.

**A conflict to settle at the same time.** In the epic, one convention takes up an issue and passes the amendment in the same gathering. Article V's long deliberation would not allow that. The story could be read as the closing vote on proposals opened years before, but it does not say so.

**What the epic assumes about the majority.** Its imagined votes pass at 85, 78 and 68 per cent and fail at 55. That suggests about two thirds, though no text says it. Germany's constitution, which the epic names as a model, asks two thirds of both chambers and places some principles beyond amendment ([Basic Law, Article 79](https://www.gesetze-im-internet.de/gg/art_79.html), opened).

**What the software does today.** A proposal must carry a closing date in a valid format. No minimum length is enforced. A design note proposes a floor for each layer, up to years for the global one (`genesis/docs/superpowers/specs/2026-06-14-elohim-substrate-passes/VISION-RECURSION-recursion-node-2026-06-14.md`). It is intent only.

**The choices left**

1. **Seven years.** Opened at one convention, decided at the next. It matches the epic and gives every proposal a full cycle of lived experience.
2. **Three and a half years.** Opened at a convention, decided at the midway review. Faster, and it gives the review a job.
3. **Two speeds.** One of the periods above for most of the text, and about a generation for the principles the code already marks as multi-generational.

**Wording for whichever is chosen**

> 2. Deliberation period of no less than [seven / three and a half] years, so that no council that opens an amendment is still sitting when it is decided

**Wording that decides nothing and could go in today**

> 2. Deliberation period of no less than a number of years still to be decided (Appendix C, question 3)

---

# Part B. Blanks that are meant to be blank

## B1. The national, community, family and personal templates

**Where:** `constitution.md:330`, "[To be completed by national community, examples:]", and every other bracket in the templates from line 313 to line 665.
**Kind:** intentional blank. Leave them.

A nation decides what flourishing means there, a community says who it is, and a family says how it makes decisions. If the project filled these in, even as samples, the sample would become the default. Appendix C, question 9 is also open: who may draft a nation's layer, and who counts as a citizen of it.

**One thing readers should be told.** A community can fill in its page today, and no agent would read it. All three places in the code that prepare an agent's constitution use `ConstitutionalStack::build_defaults`, which loads built-in text for every layer (`elohim/constitution/src/stack.rs:174`; called from `elohim/eae/src/entity.rs:115`, `elohim/elohim-agent/elohim-agent-service/src/service.rs:145` and `elohim/elohim-storage/src/services/elohim_gate.rs:491`). The family and community are passed in as names only.

**Suggested sentence, after "written as starting points for community negotiation" at the head of Part IV**

> The brackets are left empty on purpose. They belong to the people each layer binds. The software does not yet load a layer that a community has written, so for now a finished page is an agreement among people and not an instruction to an agent.

## B2. "Hash: [notarized public anchor]"

**Where:** `constitution.md:200, 316, 384`.
**Kind:** intentional blank. It is filled when a ratified text is recorded, so it follows A1 and cannot come first.

**What the software does today.** The part that would look the text up on the network is a stub that returns "Zome calls not yet implemented" (`elohim/constitution/src/verification.rs`). If a mismatch were found, the code would write a warning and carry on (`stack.rs`, `build`). Part V of the constitution says an agent refuses to operate on a text that fails its check. That is the design, and it is not built.

---

# Part C. Pointers that have gone stale

## C1. "Continue to Epic VII: [To be written] - The Planetary Consciousness Emergence"

**Where:** `governance/epic.md:1257` and `:1258`.
**Kind:** stale pointer.

The numbered series was never finished and the project has since moved to named stories. Only two pages still carry a number: Epic V (`global-orchestra.md`) and Epic VI (this one). Epic V's own recap goes from III to V, and no page calls itself Epic IV. The planetary subject promised for Epic VII is already the subject of the Global Orchestra. The "Shopping Protocol" was renamed the Value Scanner.

The stories that exist today: Value Scanner, Social Medium, Economic Coordination, Autonomous Entity (with Elohim Mutual beneath it), Governance, Public Observer, Living Memory, Found Not Crawled, Dust, Ways and Means, Sensed Never Gathered (observability), A Day That Stays With You, and the Global Orchestra.

**Wording**

> *End of The Elohim Governance Story*
>
> **Read next:** [The Elohim Global Orchestra](../global-orchestra.md), on coordinating across the planet without a world government
> **Return to where the journey began:** [The Elohim Value Scanner](../value_scanner/epic.md)

If the numbers go from the ending, they should also go from the titles of `governance/epic.md:5` and `global-orchestra.md:1`, and from the recap at `global-orchestra.md:13-19`.

## C2. "[Future versions will document constitutional amendments and protocol evolution]"

**Where:** `governance/epic.md:1264`.
**Kind:** stale pointer.

A story is the wrong place to keep the record of amendments. The constitution gives each version its own record, with a reason and proof of ratification (Part V, "Anchoring and Verification"). No amendment has happened, because nothing has been ratified.

**Wording**

> - Amendments will be recorded with the [constitution](../constitution.md) itself, each with its reasons. None has been made, because no layer has been ratified yet.

---

# Part D. Claims in the manifesto that needed evidence

## D1. Approval ratings and the exodus from Russia (line 88)

**Verdict:** supported with numbers, and one part is more awkward than the passage suggests.

- **Approval.** The Levada Center reported 77 per cent approving and 16 per cent disapproving in December 2026. Its 2026 figures moved a good deal: 79 in May, 74 in June, 79 in November ([Levada ratings](https://www.levada.ru/en/ratings/), opened). Levada's regular survey covers about 1,600 adults across Russia ([method](https://www.levada.ru/en/methods/omnibus/), opened).
- **Are the answers sincere?** Researchers tested this with a method that lets people answer indirectly. A simple reading put real support 10 to 20 points lower. Their own checks suggested the method exaggerates that gap, and they concluded that he was "roughly as popular as opinion polls suggest", for late 2020 to mid-2022 ([Frye, Gehlbach, Marquardt and Reuter, 2023](https://econpapers.repec.org/RePEc:taf:rpsaxx:v:39:y:2023:i:3:p:213-222), abstract opened).
- **Those who left.** At least 650,000 people who left after February 2022 had not returned by July 2024. The publication calls its own count low, because several popular destinations did not reply ([The Bell](https://en.thebell.io/russias-650-000-wartime-emigres/), opened).
- **Those who died.** Journalists had confirmed 300,131 Russian military deaths by name as of 18 December 2026, and say the true number is much higher. Russian officials dispute the estimates ([Meduza](https://meduza.io/en/news/2026/12/18/journalists-identify-more-than-300-000-russian-soldiers-killed-in-the-war-in-ukraine), opened). This counts Russian military dead only.

**The lesson is stronger than the one we set out to prove.** If the approval is mostly sincere, the harm is in what people were able to know before they answered. That is what the passage is about.

**Wording**

> On Russia, what can an approval rating tell us about the choices people see when state media drowns the truth in noise? In December 2026 the Levada Center found 77 per cent approving of Putin ([Levada](https://www.levada.ru/en/ratings/)). Researchers who tested whether people were hiding their real views concluded, for the years up to mid-2022, that he was roughly as popular as the polls said ([Frye and others, 2023](https://econpapers.repec.org/RePEc:taf:rpsaxx:v:39:y:2023:i:3:p:213-222)). An honest answer still depends on what a person has been allowed to learn. At least 650,000 people who left after the invasion had not returned by July 2024 ([The Bell](https://en.thebell.io/russias-650-000-wartime-emigres/)). By December 2026 journalists had confirmed by name more than 300,000 Russian soldiers killed ([Meduza](https://meduza.io/en/news/2026/12/18/journalists-identify-more-than-300-000-russian-soldiers-killed-in-the-war-in-ukraine)).

## D2. "Americans pay double what any other country pays for worse outcomes" (line 90)

**Verdict:** contradicted as written. True once narrowed.

- In 2024 the United States spent 14,775 dollars a person on health. The average of eleven comparable countries was 7,860, so the American figure is about 1.9 times as high. Switzerland, the next highest, was almost 5,000 dollars lower. That makes the American figure about one and a half times the Swiss ([Peterson-KFF Health System Tracker](https://www.healthsystemtracker.org/spending/health-spending-u-s-compare-countries/), opened; the multiples are ours, and the Swiss figure is provisional).
- The OECD reports a similar picture: over 14,880 dollars a person, 2.5 times the average of all its members, with Switzerland, Germany and Norway at about two thirds of the American level (*Health at a Glance 2025*). The OECD site refused our reader. This comes from a search summary and should be checked by a person at [oecd.org](https://www.oecd.org/en/publications/2025/11/health-at-a-glance-2025_a894f72e/full-report/health-expenditure-per-capita_affe6b0a.html).
- On outcomes, life expectancy in 2024 was 79.0 years in the United States and 82.7 in comparable countries ([Peterson-KFF](https://www.healthsystemtracker.org/chart-collection/u-s-life-expectancy-compare-countries/), opened). Life expectancy reflects more than medicine. A 2024 Commonwealth Fund comparison of ten countries reportedly ranked the United States last on outcomes and second on the process of care, so "worse at everything" would be wrong. That site also refused us, and we saw only a summary.

**Wording**

> What might we Americans ask of our health care if we knew what people elsewhere paid and how they fared? In 2024 we spent about 14,800 dollars a person. Comparable countries averaged about 7,900, and Switzerland, the next highest, spent almost 5,000 dollars less than we did ([Peterson-KFF](https://www.healthsystemtracker.org/spending/health-spending-u-s-compare-countries/)). For nearly double the average price, we live 3.7 years less than people in comparable countries ([Peterson-KFF](https://www.healthsystemtracker.org/chart-collection/u-s-life-expectancy-compare-countries/)). Medicine is only part of what sets the length of a life. We have work to do, too, before we can say which policies elsewhere have worked at scale on recidivism, poverty, gun violence, or the support owed to mothers, families, and rest.

## D3. "The Flourishing Inversion" (lines 129 to 134)

### Depression rates highest in the wealthiest nations

**Verdict:** contradicted as written.

- Interviews with 89,037 adults in 18 countries found that 14.6 per cent of people in richer countries had been depressed at some time in their life, against 11.1 per cent in low and middle income countries. For the past year the rates were nearly the same, 5.5 and 5.9 per cent. The authors think poorer recall explains much of the lifetime gap ([Bromet and others, 2011](https://pmc.ncbi.nlm.nih.gov/articles/PMC3163615), opened).
- In the 2021 Global Burden of Disease estimates, the three countries with the highest rates were Uganda, Greenland and Lesotho. The highest regions were Central and Eastern Sub-Saharan Africa, then high-income North America. The burden falls as development rises, then climbs again at the top ([British Journal of Psychiatry](https://www.cambridge.org/core/journals/the-british-journal-of-psychiatry/article/global-regional-and-national-burden-of-depressive-disorders-and-attributable-risk-factors-from-1990-to-2021-results-from-the-2021-global-burden-of-disease-study/655BDBE551BC96BE5510540BED290CD1), opened).
- Inside four rich countries, France, Germany, New Zealand and the United States, the poorest people had about twice the odds of depression of the richest (Bromet, above).

### Social isolation increasing with GDP

**Verdict:** contradicted for loneliness. Supported for living alone, which is a different thing.

- About 24 per cent of people in low-income countries feel lonely, twice the rate in high-income countries, about 11 per cent ([World Health Organization, 2025](https://www.who.int/news/item/30-06-2025-social-connection-linked-to-improved-heath-and-reduced-risk-of-early-death), opened).
- A 2025 Gallup survey of about 140 countries found the same direction: 28 per cent where income is below 5,000 dollars a person, 16 per cent where it is above 40,000. Within countries, 32 per cent of people struggling on their income felt lonely, against 15 per cent of those living comfortably ([Our World in Data](https://ourworldindata.org/data-insights/many-people-feel-lonely-especially-in-poorer-countries), opened).
- Living alone does rise with national income ([Our World in Data](https://ourworldindata.org/social-connections-and-loneliness), opened). The same page notes that the Scandinavian countries where many people live alone are also where people most often say they have someone to count on.

### Meaning and purpose declining as comfort increases

**Verdict:** partly supported. This is the strongest of the four.

- In a 2007 survey of over 140,000 people in 132 countries, people in poorer countries reported more meaning in life and people in richer ones more satisfaction. Suicide rates were higher in the richer countries. The authors link the difference to religion's place in daily life ([Association for Psychological Science, on Oishi and Diener](https://www.psychologicalscience.org/news/releases/residents-of-poorer-nations-find-greater-meaning-in-life.html), opened).
- This compares countries at one moment. It does not show meaning falling as a country grows richer, so "declining" goes too far. We found no later study that settles it.

### Community bonds weakening as individual wealth grows

**Verdict:** contradicted between countries for trust. Not shown for individuals.

- Trust between strangers rises with national income, a "strong positive relationship". More than 60 per cent of people in Norway and Sweden say most people can be trusted, and under 10 per cent in Colombia, Brazil and Peru. Trust is lower where inequality is higher ([Our World in Data](https://ourworldindata.org/trust), opened).
- An OECD report from October 2025 reportedly finds a small, steady fall in daily face-to-face contact in 21 European countries between 2006 and 2022. We saw only a search summary, because the site refused us.

**What this teaches.** Poverty isolates people. A richer country is usually a less lonely and more trusting one. What wealth does not reliably bring is meaning, and what goes with weak trust is inequality. That is a better foundation for an economy that limits accumulation than the claim that wealth itself makes people miserable.

**Wording, to replace lines 129 to 136**

> We began with a suspicion that nations grow sadder as they grow richer. When we checked, most of it was wrong, and we would rather show you that than hide it.
>
> - **Loneliness** is about twice as common in low-income countries as in high-income ones ([World Health Organization](https://www.who.int/news/item/30-06-2025-social-connection-linked-to-improved-heath-and-reduced-risk-of-early-death)). Poverty isolates people.
> - **Depression** is highest in no single kind of country. Some of the highest rates are in Uganda, Greenland and Lesotho, and North America also ranks high among the world's regions ([British Journal of Psychiatry](https://www.cambridge.org/core/journals/the-british-journal-of-psychiatry/article/global-regional-and-national-burden-of-depressive-disorders-and-attributable-risk-factors-from-1990-to-2021-results-from-the-2021-global-burden-of-disease-study/655BDBE551BC96BE5510540BED290CD1)).
> - **Meaning** is where wealth falls short. In a survey of 132 countries, people in poorer nations reported more of it, though people in richer ones were more satisfied ([Oishi and Diener](https://www.psychologicalscience.org/news/releases/residents-of-poorer-nations-find-greater-meaning-in-life.html)).
> - **Trust** in strangers is higher in richer countries and lower where inequality is higher ([Our World in Data](https://ourworldindata.org/trust)).
>
> So enough matters a great deal, and how it is shared matters too. A number that only counts the total can go up while the people it leaves out are lonelier and trust each other less.

The section title may need to change with it. "What the Total Leaves Out" would fit.

## D4. Workers with half the seats in Germany (line 605)

**Verdict:** supported by law, narrower in practice.

- Companies of certain legal forms with more than 2,000 employees must have equal numbers of owner and worker representatives on the supervisory board. Some political, religious, charitable and press bodies are exempt ([Codetermination Act, sections 1 and 7](https://www.gesetze-im-internet.de/mitbestg/BJNR011530976.html), opened).
- If a repeated vote is tied, the chair has a second vote ([section 29](https://www.gesetze-im-internet.de/mitbestg/__29.html), opened). The chair is elected by two thirds of the board. If that fails, the owners' members choose the chair and the workers' members choose the deputy ([section 27](https://www.gesetze-im-internet.de/mitbestg/__27.html), opened). The deputy has no second vote.
- Above 500 employees, workers hold one third of the seats ([One-Third Participation Act, sections 1 and 4](https://www.gesetze-im-internet.de/drittelbg/BJNR097410004.html), opened).
- Coal and steel companies above 1,000 employees have a stronger version: eleven seats, five on each side and one more member ([1951 Act, sections 1 and 4](https://www.gesetze-im-internet.de/montanmitbestg/BJNR003470951.html), opened).
- In 2025, 665 of 1,168 companies above 2,000 employees without an exemption actually had an equal board, which is 57 per cent ([press notice of 5 October 2026](https://www.datev.de/web/de/berufsgruppenuebergreifend/nachrichten/ndsr/wirtschaft/Mitbestimmte-Unternehmen-bei-Digitalisierung-erfolgreicher-geplante-EU-Inc-bedroht-Mitbestimmung), opened; the count is from the union-linked Hans Böckler Foundation). In 2022 it was 656 of 1,084, about 60 per cent. The foundation says 256 firms used legal gaps and 172 ignored the law ([Hans Böckler Foundation](https://www.boeckler.de/de/pressemitteilungen-2675-erosion-der-unternehmensmitbestimmung-beschaeftigte-ohne-paritatische-mitbestimmung-61219.htm), opened).

**What this teaches.** A good rule in ordinary law wears away through gaps and neglect. That is the manifesto's own argument for building limits into the structure, and Germany illustrates it better than an unqualified success would.

**Wording**

> - **Codetermination (Mitbestimmung)** - In German corporations with more than 2,000 employees, with some exemptions, the law gives workers half the seats on the supervisory board. If a repeated vote is tied, the chair, whom the owners' side can choose, has a second vote ([Codetermination Act](https://www.gesetze-im-internet.de/mitbestg/BJNR011530976.html)). Above 500 employees they hold a third ([One-Third Participation Act](https://www.gesetze-im-internet.de/drittelbg/BJNR097410004.html)). The practice falls short of the law. In 2025 only 665 of the 1,168 companies this large had an equal board ([Hans Böckler Foundation figures](https://www.datev.de/web/de/berufsgruppenuebergreifend/nachrichten/ndsr/wirtschaft/Mitbestimmte-Unternehmen-bei-Digitalisierung-erfolgreicher-geplante-EU-Inc-bedroht-Mitbestimmung)). Even a good rule wears away when it can be avoided.

## D5. "Roughly €8 billion annually for independent media" (line 606)

**Verdict:** supported, and slightly low.

The household broadcasting fee brought in about 8.74 billion euros in 2024, down from 9.02 billion in 2023. Of the 2024 total, 8.57 billion went to the public broadcasters ARD, ZDF and Deutschlandradio, and 164.6 million to the state media authorities ([Beitragsservice, 5 June 2025](https://www.rundfunkbeitrag.de/pressreleases/beitragsservice-stellt-jahresbericht-2024-vor-beitragsertraege-nach-sondereffekten-des-bundesweiten-meldedatenabgleichs-ruecklaeufig-3390162.pdf), opened). This is money for public broadcasters, not for independent media in general. "Creating antibodies against propaganda" is a claim about effect, and this source does not test it.

**Wording**

> - **Public media as democratic infrastructure** - Households pay a fee that brought in about €8.7 billion in 2024, nearly all of it for the public broadcasters ([Beitragsservice](https://www.rundfunkbeitrag.de/pressreleases/beitragsservice-stellt-jahresbericht-2024-vor-beitragsertraege-nach-sondereffekten-des-bundesweiten-meldedatenabgleichs-ruecklaeufig-3390162.pdf)). The hope is that a public with a shared, reliable source is harder to deceive.

## D6. Capital growing 10 to 12 per cent a year with low taxes (lines 952 to 954)

**Verdict:** supported for one market, before inflation and tax. Too strong as a general rate.

- Large American companies returned 10.0 per cent a year, compounded, from 1928 to 2025 with dividends reinvested. For 1976 to 2025 it was 11.9 per cent ([Damodaran, New York University](https://pages.stern.nyu.edu/~adamodar/New_Home_Page/datafile/histretSP.html), opened; the averages are our calculation from his yearly table).
- After inflation those become about 6.7 and 8.0 per cent (our calculation, using the [Minneapolis Fed price index](https://www.minneapolisfed.org/about-us/monetary-policy/inflation-calculator/consumer-price-index-1913-), opened).
- It is not steady. Of the 69 thirty-year stretches in that table, 37 averaged between 10 and 12 per cent, 13 were lower and 19 higher. From 2000 to 2009 the return was slightly below zero.
- On tax, a 2025 study put the total rate of the 400 richest American households at 24 per cent of their economic income in 2018 to 2020. The whole population paid 30 per cent and the highest-paid workers 45 ([Balkir, Saez, Yagan and Zucman](https://ideas.repec.org/p/nbr/nberwo/34170.html), abstract opened). Other economists dispute the method, as we saw in a search summary.
- This is the market that did best. It should not stand for the world.

**Wording, to replace line 954**

> That rate is real for one market. Large American companies returned about 10 per cent a year from 1928 to 2025, and nearly 12 per cent over the last fifty of those years, before inflation and tax ([Damodaran](https://pages.stern.nyu.edu/~adamodar/New_Home_Page/datafile/histretSP.html)). After inflation it was closer to 7 or 8, and there were decades with nothing at all. As for low taxes, one recent study found that the 400 richest American households paid 24 per cent of their income in all taxes, while the highest-paid workers paid 45 ([Balkir and others, 2025](https://ideas.repec.org/p/nbr/nberwo/34170.html)). Other economists dispute how that income was measured.

## D7. The turn into political power at 10 to 15 million dollars (line 960)

**Verdict:** no evidence found for that turning point, and some against there being one.

- A 2011 survey of 83 very wealthy people in the Chicago area found them unusually active: 68 per cent had given money to politics, 47 per cent had contacted a congressional office, and 21 per cent had gathered donations from others. Half had 7.5 million dollars or less ([Page, Bartels and Seawright, 2013](https://faculty.wcas.northwestern.edu/~jnd260/cab/CAB2012%20-%20Page1.pdf), opened).
- On regulating industry, views shifted steadily with wealth, from people under 5 million dollars to people near 40 million. The authors call it "a substantial linear relationship". That measures opinion, not power, in a small sample from one city.
- Ingrid Robeyns, a philosopher already cited in the manifesto, proposes 10 million euros as a political limit. She calls it "an estimate" and "a contribution to the discussion", made for the Netherlands ([Utrecht University](https://uu.nl/en/in-the-media/what-is-limitarianism-professor-ingrid-robeyns-explains), opened).

**This is good news for the design.** The protocol's settled principle is friction that rises as accumulation rises, with no single cliff. The code already follows it: the limit a community may ratify is a share of concentration inside fixed bounds, with no dollar figure (`elohim/holochain/dna/mishpat/zomes/mishpat/src/commitments.rs`, `C_TARGET_WALL`, 0.05 to 0.30; the bounds are marked there as awaiting a decision). The national template leaves the wealth threshold to each nation.

**Wording**

> **Where does a fortune turn into political power?** We once suggested 10 to 15 million dollars. We looked for evidence of a turning point and did not find one. In a small survey of very wealthy Americans, half of whom had 7.5 million dollars or less, nearly half had contacted a congressional office and two thirds had given money to politics. Their views on regulation moved steadily with their wealth, with no sudden step ([Page, Bartels and Seawright, 2013](https://faculty.wcas.northwestern.edu/~jnd260/cab/CAB2012%20-%20Page1.pdf)). The philosopher Ingrid Robeyns proposes a ceiling of 10 million euros for the Netherlands, and calls it an estimate ([Utrecht University](https://uu.nl/en/in-the-media/what-is-limitarianism-professor-ingrid-robeyns-explains)). A slope is a better picture than a line, and it is the one this design follows. The constitution sets no dollar amount.

## D8. "Protect the first $10-15 million" (lines 966 and 967)

**Kind:** needs a ruling. The tag asks for a source, but no source can settle it.

How much a family may keep without question is a choice about what is enough. Evidence can inform it. It cannot make it. The constitution already gives the choice to each nation ("Wealth threshold for this nation: [calibrated to median, context]"), and Appendix C, question 1 asks whether there should be a global one. A dollar figure in the manifesto quietly answers both.

**The choices left**

1. Remove the figure and point to the national layer.
2. Keep it as a plainly labelled example.
3. Express it as a multiple of what a typical household holds, so it means the same thing in different countries.

**Wording for the first, which agrees with the constitution as it stands**

> - An individual or family trust would **protect a sufficient amount**, set by each nation in its own layer of the constitution, securing autonomy and dignity across generations.
> - **Everything above that amount** would come to the table.

## D9. The closing note (line 1134)

This paragraph lists the claims above as unverified. Once the steward has accepted wording for D1 to D8, it should go.

**Wording, to replace it**

> We checked the figures in this document against the sources linked beside them. Several of our first claims were wrong or too broad, and the text now says so. If you find a better source, tell us.

---

# Part E. Found along the way

These are not bracketed blanks, but they affect how the answers above will be read.

1. **The program and the document disagree about the global layer.** The document has four existential boundaries. The code has five, adding protection of children (`elohim/constitution/src/layers/global.rs`). The code marks dignity, flourishing and love as impossible to change "by any means". The document allows an amendment to anything except the four boundaries, and `values-forward.md:210` says even the deepest commitments can be amended in principle. Someone should decide whether child protection belongs in the text, and which account of "never" is right.
2. **The epic says things are built that are not.** `governance/epic.md`, in the Epilogue, lists "Blockchain constitutional layers: Built". Stance I.2 says there is no blockchain, and A1 and B2 above show the constitutional layers are not anchored. "Deliberation platforms: Built" is also too strong: the collective voting scenarios are all marked unfinished (`genesis/a2o/features/qahal/collective-governance.feature`). Suggested: "What we still have to build: a way to record a constitution so that every change shows, a fair draw for councils, and the tools for a long deliberation."
3. **The vote count needs repair before it decides anything important.** Late votes, zero thresholds, percentages and votes against are described in A1.

# What was not checked

- The OECD and Commonwealth Fund sites refused our reader. Their figures come from search summaries, are marked, and are not used in any proposed wording.
- The statements about code come from reading it. No test was run for this account.
- The German sources were read through a tool that summarises and quotes. A German speaker should read sections 27 and 29 before the wording in D4 is published.
