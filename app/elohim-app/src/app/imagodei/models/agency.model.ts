/**
 * Agency Model - Human-centered autonomy representation.
 *
 * Stages have two roles:
 *   1. **Progression stages** (visitor → hosted → app-steward → node-steward)
 *      form the identity-authority graduation ladder. UI surfaces like the
 *      stage-progression chips and `getNextStage()` walk this ladder.
 *   2. **Recovery modes** (hosted-steward) name in-between states a steward
 *      may temporarily occupy when their authoritative peer-native portal is
 *      unreachable.
 *
 * Happy path when a graduated steward signs in through a doorway: the
 * doorway handles routing and the elohim-storage captive-OAuth portal
 * ceremony only — the DHT/conductor/agent compute happens on the steward's
 * own device or home node, NOT the doorway. The session shows as
 * `app-steward` (or `node-steward`). The doorway is purely a router/proxy
 * in this case; the steward's peer-native portal is the identity provider
 * end-to-end.
 *
 * Failover (hosted-steward) — recovery mode: when the steward's own device
 * is unreachable, the doorway temporarily provides DHT/conductor compute
 * for the steward (the same way it does for `hosted` users) so they can
 * see their content (via DHT shards + resilient backups), register a new
 * device, and restore reciprocal commitments. Identity authority still
 * belongs to the steward's peer-native portal — the doorway is a relying
 * party here, not an identity provider. Once the steward's portal/device
 * comes back online, they return to `app-steward` or `node-steward`.
 *
 * Conductor-compute / identity-authority matrix:
 *
 *   | Stage          | Conductor compute     | Identity authority           |
 *   |----------------|-----------------------|------------------------------|
 *   | visitor        | none (session-only)   | none                         |
 *   | hosted         | doorway               | doorway (IdP + relying party)|
 *   | hosted-steward | doorway (recovery)    | steward's peer-native portal |
 *   | app-steward    | steward's device      | steward's peer-native portal |
 *   | node-steward   | steward's home node   | steward's peer-native portal |
 *
 * Recovery modes carry `isRecoveryMode: true` and are excluded from the
 * progression ladder (chip display, `getNextStage()`).
 *
 * See genesis/docs/plans/2026-05-19-doorway-stewardship-chain-design.md
 * and project_m5_reframe_auth_portal_convergence in memory.
 */

export type AgencyStage = 'visitor' | 'hosted' | 'hosted-steward' | 'app-steward' | 'node-steward';

/**
 * Detailed information about each agency stage.
 */
export interface AgencyStageInfo {
  stage: AgencyStage;
  label: string;
  tagline: string;
  description: string;
  icon: string;
  benefits: string[];
  limitations: string[];
  order: number;
  /**
   * When true, this stage is a recovery / fallback mode rather than a step
   * on the identity-authority progression ladder. The stage-progression UI
   * skips recovery modes, and `getNextStage()` walks over them.
   *
   * Currently only `hosted-steward` carries this flag — it names the state
   * of a graduated steward signing in through a doorway because their own
   * device or node is unreachable. Authoritative identity still lives on
   * the steward's peer-native portal.
   */
  isRecoveryMode?: boolean;
}

/**
 * Where different types of data are stored.
 */
export type DataLocation =
  | 'browser-memory'
  | 'browser-storage'
  | 'hosted-server'
  | 'local-holochain'
  | 'dht'
  | 'encrypted-backup';

/**
 * Categories of user data.
 */
export type DataCategory =
  | 'identity'
  | 'progress'
  | 'preferences'
  | 'content-affinity'
  | 'social'
  | 'credentials';

/**
 * Data residency item - describes where a type of data lives.
 */
export interface DataResidencyItem {
  category: DataCategory;
  label: string;
  description: string;
  location: DataLocation;
  locationLabel: string;
  icon: string;
  controlledBy: 'user' | 'elohim' | 'network';
  exportable: boolean;
  deletable: boolean;
}

/**
 * Connection status for network participation.
 */
export interface ConnectionStatus {
  state: 'offline' | 'connecting' | 'connected' | 'syncing' | 'error';
  label: string;
  description?: string;
  lastSync?: Date;
  peerCount?: number;
  latency?: number;
}

/**
 * Key/credential information for display.
 */
export interface KeyInfo {
  type: 'agent-pubkey' | 'signing-key' | 'capability-secret';
  label: string;
  value: string;
  truncated: string;
  created?: Date;
  expires?: Date;
  canExport: boolean;
  canRevoke: boolean;
}

/**
 * Network participation statistics.
 */
export interface NetworkStats {
  connectedSince?: Date;
  totalPeers: number;
  dataShared: number;
  dataReceived: number;
  uptime?: number;
}

/**
 * Migration progress when upgrading sovereignty stage.
 */
export interface MigrationProgress {
  status: 'pending' | 'in-progress' | 'completed' | 'failed';
  currentStep: string;
  totalSteps: number;
  completedSteps: number;
  error?: string;
}

/**
 * Complete agency state for a user.
 */
export interface AgencyState {
  currentStage: AgencyStage;
  stageInfo: AgencyStageInfo;
  connectionStatus: ConnectionStatus;
  dataResidency: DataResidencyItem[];
  keys: KeyInfo[];
  hasStoredCredentials: boolean;
  networkStats?: NetworkStats;
  migrationAvailable: boolean;
  migrationTarget?: AgencyStage;
  migrationProgress?: MigrationProgress;
}

// Data residency constants (used across stage definitions)
const LABEL_LEARNING_PROGRESS = 'Learning progress';
const LOC_BROWSER_STORAGE: DataLocation = 'browser-storage';
const LOC_LABEL_BROWSER_STORAGE = 'Browser Storage';
const CAT_CONTENT_AFFINITY: DataCategory = 'content-affinity';
const LABEL_CONTENT_AFFINITY = 'What matters to you';
const DESC_CONTENT_AFFINITY = 'What you marked as mattering to you';
const LOC_LABEL_DHT_NETWORK = 'DHT Network';
const LOC_LOCAL_HOLOCHAIN: DataLocation = 'local-holochain';

/**
 * Stage definitions with human-friendly descriptions.
 */
export const AGENCY_STAGES: Record<AgencyStage, AgencyStageInfo> = {
  visitor: {
    stage: 'visitor',
    label: 'Visitor',
    tagline: 'Exploring anonymously',
    description:
      'What you do here is kept only in this browser. You need no account, and it goes when you clear the browser.',
    icon: 'explore',
    benefits: ['No account needed', 'Nothing about you is sent on', 'Look around freely'],
    limitations: [
      'Your progress stays in this browser',
      'Some content asks you to sign in',
      'You cannot take part in community decisions',
    ],
    order: 1,
  },

  hosted: {
    stage: 'hosted',
    label: 'Hosted Visitor',
    tagline: 'A doorway holds your keys',
    description:
      'Your account lives at a doorway, which keeps your keys for you. You can move it onto your own device whenever you are ready.',
    icon: 'cloud',
    benefits: [
      'Your progress is saved',
      'You can sign in from any device',
      'You can take part in everything',
      'There is nothing to install',
    ],
    limitations: [
      'The people who run the doorway hold your keys',
      'You depend on this doorway being up',
    ],
    order: 2,
  },

  'hosted-steward': {
    stage: 'hosted-steward',
    label: 'Hosted Steward',
    tagline: 'A steward in recovery — doorway temporarily hosts your conductor',
    description:
      'Your own device cannot be reached, so you signed in through a doorway. It does the work your device normally does, so you can see your things and add a new device. Your identity is still yours: when your device is back, you go back to using it.',
    icon: 'cloud_done',
    benefits: [
      'You can see your content from the copies others keep for you',
      'You can add a new device',
      'You can pick up the promises you had made',
      'Your identity stays yours',
    ],
    limitations: [
      'The doorway is doing the work, not your own device',
      'Some sensitive actions wait until your device is back',
      'This is for getting back on your feet, not for the long term',
    ],
    order: 3,
    isRecoveryMode: true,
  },

  'app-steward': {
    stage: 'app-steward',
    label: 'App Steward',
    tagline: 'Keys on your device',
    description:
      'Your identity and your keys live on your device. It catches up with everyone else when it is online.',
    icon: 'smartphone',
    benefits: [
      'You hold your own keys',
      'Your things are kept on your device',
      'It works without the internet',
    ],
    limitations: [
      'You look after the device yourself',
      'It catches up only when online',
      'You need to install the app',
    ],
    order: 4,
  },

  'node-steward': {
    stage: 'node-steward',
    label: 'Node Steward',
    tagline: 'Always-on infrastructure',
    description: 'You run a device that is always on, for yourself and for people you trust.',
    icon: 'dns',
    benefits: [
      'You hold your own keys',
      'Your account is always reachable',
      'You can look after accounts for people you trust',
    ],
    limitations: [
      'It takes some setting up',
      'You pay for the device and its power',
      'You keep it running',
    ],
    order: 5,
  },
};

/**
 * Get the next stage on the progression ladder.
 *
 * Walks AGENCY_STAGES by `order`, skipping any stage with `isRecoveryMode: true`.
 * For example, `getNextStage('hosted')` returns `'app-steward'` — `hosted-steward`
 * is a recovery mode, not a step on the upgrade ladder.
 */
export function getNextStage(current: AgencyStage): AgencyStage | null {
  if (AGENCY_STAGES[current].isRecoveryMode) {
    // A recovery mode has no "next" on the progression ladder. The steward's
    // resolution is to restore peer-native authority, not graduate further.
    return null;
  }
  const order = AGENCY_STAGES[current].order;
  const next = Object.values(AGENCY_STAGES)
    .filter(s => !s.isRecoveryMode)
    .sort((a, b) => a.order - b.order)
    .find(s => s.order > order);
  return next?.stage ?? null;
}

/**
 * The progression ladder — all stages excluding recovery modes, sorted by order.
 * UI surfaces (e.g. the stage-progression chips on the device-stewardship upgrade
 * prompt) should iterate this rather than Object.values(AGENCY_STAGES).
 */
export const PROGRESSION_STAGES: AgencyStageInfo[] = Object.values(AGENCY_STAGES)
  .filter(s => !s.isRecoveryMode)
  .sort((a, b) => a.order - b.order);

/**
 * Check if a stage has greater agency than another.
 */
export function hasGreaterAgency(a: AgencyStage, b: AgencyStage): boolean {
  return AGENCY_STAGES[a].order > AGENCY_STAGES[b].order;
}

/**
 * Get data residency for visitor stage.
 */
export function getVisitorDataResidency(): DataResidencyItem[] {
  return [
    {
      category: 'identity',
      label: 'Identity',
      description: 'A name for this visit only',
      location: 'browser-memory',
      locationLabel: 'Browser Memory',
      icon: 'person_outline',
      controlledBy: 'user',
      exportable: false,
      deletable: false,
    },
    {
      category: 'progress',
      label: LABEL_LEARNING_PROGRESS,
      description: 'Paths started, steps completed',
      location: LOC_BROWSER_STORAGE,
      locationLabel: LOC_LABEL_BROWSER_STORAGE,
      icon: 'school',
      controlledBy: 'user',
      exportable: true,
      deletable: true,
    },
    {
      category: 'preferences',
      label: 'Preferences',
      description: 'Your name and settings',
      location: LOC_BROWSER_STORAGE,
      locationLabel: LOC_LABEL_BROWSER_STORAGE,
      icon: 'settings',
      controlledBy: 'user',
      exportable: true,
      deletable: true,
    },
    {
      category: CAT_CONTENT_AFFINITY,
      label: LABEL_CONTENT_AFFINITY,
      description: DESC_CONTENT_AFFINITY,
      location: LOC_BROWSER_STORAGE,
      locationLabel: LOC_LABEL_BROWSER_STORAGE,
      icon: 'favorite',
      controlledBy: 'user',
      exportable: true,
      deletable: true,
    },
  ];
}

/**
 * Get data residency for hosted user stage.
 */
export function getHostedDataResidency(): DataResidencyItem[] {
  return [
    {
      category: 'identity',
      label: 'Identity keys',
      description: 'What proves that you are you. The doorway keeps these for you.',
      location: 'hosted-server',
      locationLabel: 'Elohim Server',
      icon: 'vpn_key',
      controlledBy: 'elohim',
      exportable: true,
      deletable: false,
    },
    {
      category: 'progress',
      label: LABEL_LEARNING_PROGRESS,
      description: 'Your paths, your steps and what you have shown you know',
      location: 'dht',
      locationLabel: LOC_LABEL_DHT_NETWORK,
      icon: 'school',
      controlledBy: 'network',
      exportable: true,
      deletable: false,
    },
    {
      category: 'preferences',
      label: 'Preferences',
      description: 'Your profile and settings',
      location: 'dht',
      locationLabel: LOC_LABEL_DHT_NETWORK,
      icon: 'settings',
      controlledBy: 'network',
      exportable: true,
      deletable: true,
    },
    {
      category: CAT_CONTENT_AFFINITY,
      label: LABEL_CONTENT_AFFINITY,
      description: DESC_CONTENT_AFFINITY,
      location: 'dht',
      locationLabel: LOC_LABEL_DHT_NETWORK,
      icon: 'favorite',
      controlledBy: 'network',
      exportable: true,
      deletable: true,
    },
    {
      category: 'social',
      label: 'Relationships',
      description: 'The people you are connected to',
      location: 'dht',
      locationLabel: LOC_LABEL_DHT_NETWORK,
      icon: 'people',
      controlledBy: 'network',
      exportable: true,
      deletable: false,
    },
    {
      category: 'credentials',
      label: 'Credentials',
      description: 'What others have vouched for about you',
      location: 'dht',
      locationLabel: LOC_LABEL_DHT_NETWORK,
      icon: 'verified',
      controlledBy: 'network',
      exportable: true,
      deletable: false,
    },
  ];
}

/**
 * Get data residency for app user stage.
 */
export function getAppUserDataResidency(): DataResidencyItem[] {
  return [
    {
      category: 'identity',
      label: 'Identity keys',
      description: 'What proves that you are you. Only you hold these.',
      location: LOC_LOCAL_HOLOCHAIN,
      locationLabel: 'Your Device',
      icon: 'vpn_key',
      controlledBy: 'user',
      exportable: true,
      deletable: false,
    },
    {
      category: 'progress',
      label: LABEL_LEARNING_PROGRESS,
      description: 'Your paths, your steps and what you have shown you know',
      location: 'dht',
      locationLabel: LOC_LABEL_DHT_NETWORK,
      icon: 'school',
      controlledBy: 'user',
      exportable: true,
      deletable: false,
    },
    {
      category: 'preferences',
      label: 'Preferences',
      description: 'Your profile and settings',
      location: LOC_LOCAL_HOLOCHAIN,
      locationLabel: 'Your Device + DHT',
      icon: 'settings',
      controlledBy: 'user',
      exportable: true,
      deletable: true,
    },
    {
      category: CAT_CONTENT_AFFINITY,
      label: LABEL_CONTENT_AFFINITY,
      description: DESC_CONTENT_AFFINITY,
      location: LOC_LOCAL_HOLOCHAIN,
      locationLabel: 'Your Device',
      icon: 'favorite',
      controlledBy: 'user',
      exportable: true,
      deletable: true,
    },
    {
      category: 'social',
      label: 'Relationships',
      description: 'The people you are connected to',
      location: 'dht',
      locationLabel: LOC_LABEL_DHT_NETWORK,
      icon: 'people',
      controlledBy: 'user',
      exportable: true,
      deletable: false,
    },
    {
      category: 'credentials',
      label: 'Credentials',
      description: 'What others have vouched for about you',
      location: 'dht',
      locationLabel: LOC_LABEL_DHT_NETWORK,
      icon: 'badge',
      controlledBy: 'user',
      exportable: true,
      deletable: false,
    },
  ];
}
