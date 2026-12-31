/**
 * The words people read for the short codes the node stores. One table for each
 * kind of code, shared by the form that sets it and the page that shows it.
 */

export interface Choice {
  readonly value: string;
  readonly label: string;
}

/** Why a challenge is made. */
export const GROUNDS_OPTIONS: readonly Choice[] = [
  { value: 'factual-error', label: 'A fact is wrong' },
  { value: 'misapplication', label: 'It is used where it does not fit' },
  { value: 'bias', label: 'It is one-sided' },
  { value: 'inconsistency', label: 'It contradicts itself or something else here' },
  { value: 'outdated', label: 'It is out of date' },
  { value: 'harmful', label: 'It could hurt someone' },
  { value: 'procedural', label: 'A step was skipped' },
];

/** How the person who files it is connected to the thing they question. */
export const STANDING_OPTIONS: readonly Choice[] = [
  { value: 'steward', label: 'I help look after it' },
  { value: 'learner', label: 'I am learning from it' },
  { value: 'community-member', label: 'I belong to the community it affects' },
  { value: 'subject-expert', label: 'I know this subject well' },
];

/** The same answers, said about somebody else. */
const STANDING_WORDS: Record<string, string> = {
  steward: 'They help look after it',
  learner: 'They are learning from it',
  'community-member': 'They belong to the community it affects',
  'subject-expert': 'They know this subject well',
};

/** What the person hopes will happen. */
export const OUTCOME_OPTIONS: readonly Choice[] = [
  { value: '', label: 'I have nothing particular in mind' },
  { value: 'correction', label: 'Correct it' },
  { value: 'retraction', label: 'Take it down' },
  { value: 'review', label: 'Have its stewards look at it again' },
  { value: 'amendment', label: 'Add to it or reword it' },
];

const CHALLENGE_STATES: Record<string, string> = {
  pending: 'Waiting for an answer',
  filed: 'Waiting for an answer',
  acknowledged: 'Seen, and waiting for an answer',
  'under-review': 'Being looked at',
  'additional-info-needed': 'Waiting to hear more',
  escalated: 'Passed on to be looked at again',
  responded: 'Answered',
  upheld: 'Accepted',
  dismissed: 'Not accepted',
  resolved: 'Settled',
  appealed: 'Being looked at again',
  withdrawn: 'Taken back',
};

/** What kind of group it is. */
const LAYERS: Record<string, string> = {
  family: 'Family',
  neighborhood: 'Neighborhood',
  faith: 'Faith community',
  education: 'Learning together',
  interest: 'Shared interest',
  geographic: 'Shared place',
  workplace: 'Workplace',
  economic: 'Livelihood',
  community: 'Community group',
};

/** Who can see it. */
const REACH: Record<string, string> = {
  private: 'Private',
  self: 'Private',
  intimate: 'Shared with those closest',
  close: 'Shared with those closest',
  trusted: 'Shared with people they trust',
  familiar: 'Shared with people they know',
  local: 'Open to neighbors',
  neighborhood: 'Open to neighbors',
  community: 'Open to the community',
  commons: 'Open to everyone',
  public: 'Open to everyone',
};

const PROPOSAL_STATES: Record<string, string> = {
  draft: 'Being written',
  discussion: 'Being talked over',
  open: 'Open',
  voting: 'Waiting for a vote',
  decided: 'Decided',
  passed: 'Agreed',
  approved: 'Agreed',
  rejected: 'Not agreed',
  closed: 'Votes are in',
  implemented: 'Done',
};

const PROPOSAL_KINDS: Record<string, string> = {
  consent: 'Goes ahead unless someone objects',
  consensus: 'Needs everyone to agree',
  advice: 'Asking for advice',
  'sense-check': 'Asking how people feel',
  'ranked-choice': 'Settled by putting the choices in order',
  'dot-vote': 'Spread a few votes over the choices',
  'score-vote': 'Give each choice a score',
};

const KINDS: Record<string, string> = {
  content: 'something to read or learn from',
  path: 'a learning path',
  collective: 'a group',
  proposal: 'a proposal',
  policy: 'a policy',
};

/** A code no table knows, written as ordinary words: `block-captain` is "Block captain". */
export function plainWords(code: string): string {
  const words = code.replaceAll(/[-_]+/g, ' ').trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

function labelIn(choices: readonly Choice[], value: string): string {
  return choices.find(choice => choice.value === value)?.label ?? plainWords(value);
}

export const groundsLabel = (value: string): string => labelIn(GROUNDS_OPTIONS, value);
export const outcomeLabel = (value: string): string => labelIn(OUTCOME_OPTIONS, value);
export const standingLabel = (value: string): string => STANDING_WORDS[value] ?? plainWords(value);
export const challengeStateLabel = (value: string): string =>
  CHALLENGE_STATES[value] ?? plainWords(value);
export const layerLabel = (value: string): string => LAYERS[value] ?? plainWords(value);
export const reachLabel = (value: string): string => REACH[value] ?? plainWords(value);
export const proposalStateLabel = (value: string): string =>
  PROPOSAL_STATES[value] ?? plainWords(value);
export const proposalKindLabel = (value: string): string =>
  PROPOSAL_KINDS[value] ?? plainWords(value);

/** What sort of thing is being talked about, as the end of a sentence. */
export const kindWords = (value: string): string => KINDS[value] ?? 'something here';

/**
 * A group's description without the note about where its records are kept. The
 * node's own data opens many of them with "Compute shard", which says nothing
 * about the people.
 */
export function shownDescription(description: string | null | undefined): string | null {
  if (!description || description.startsWith('Compute shard')) return null;
  return description;
}
