import { pipelineStages } from '../components/dashboard/tabs/pipeline-tab.component';
import {
  toFederatedDoorways,
  toFederationPeers,
  toGraduationPending,
  toNode,
  toResources,
  toStatus,
  usersQuery,
  type NodeWire,
  type StatusWire,
} from './doorway-wire';

const machine = { cpu: { total: 24 }, memory: { total: 135 } };

describe('the doorway wire', () => {
  it('takes the cache hit rate as the percentage it already is', () => {
    const cache = { entries: 3, hits: 220, misses: 14, hitRate: 94.017 };
    expect(toResources({ ...machine, cache }).cache.hitRatePercent).toBe(94.017);
  });

  it('has no hit rate before the first lookup', () => {
    const cache = { entries: 0, hits: 0, misses: 0, hitRate: 0 };
    expect(toResources({ ...machine, cache }).cache.hitRatePercent).toBeNull();
  });

  it('does not pass off the starting score as a measured one', () => {
    const silent = { combinedScore: 0.5, impactScore: null, lastHeartbeatSecsAgo: null };
    expect(toNode(silent as NodeWire).combinedScore).toBeNull();
    expect(toNode({ ...silent, lastHeartbeatSecsAgo: 4 } as NodeWire).combinedScore).toBe(0.5);
  });

  it('counts no records without a database, and says how each asked doorway answered', () => {
    const peers = ['healthy', 'degraded', 'unreachable'].map(consensusStatus => ({
      doorwayId: consensusStatus,
      consensusStatus,
    }));
    const wire = {
      mongodb_connected: false,
      contentAvailable: 0,
      conductor: {},
      storage: {},
      cache: {},
      federation: { peers },
      compute: { build: {}, resources: {} },
    } as unknown as StatusWire;
    expect(toStatus(wire).contentAvailable).toBeNull();
    expect(toStatus({ ...wire, mongodb_connected: true }).contentAvailable).toBe(0);
    expect(toStatus(wire).federation.peers.map(peer => peer.answer)).toEqual([
      'answering',
      'troubled',
      'silent',
    ]);
  });

  it('reads the snake_case federation fields', () => {
    const doorway = { url: '', identity_root: null, region: null, tier: '', capabilities: [] };
    const doorways = toFederatedDoorways({
      doorways: [
        { ...doorway, id: 'here' },
        { ...doorway, id: 'there' },
      ],
      self_id: 'here',
    });
    expect(doorways.map(d => d.isSelf)).toEqual([true, false]);

    const [peer] = toFederationPeers({
      peers: [{ url: '', reachable: true, doorway_id: 'there', region: null, capabilities: [] }],
    });
    expect(peer.doorwayId).toBe('there');
  });

  it('leaves people who closed their account out of those ready to move', () => {
    const person = { id: '', agentPubKey: '', keyExportedAt: null };
    const wire = {
      users: ['ana', 'closed:1798700000000:ben'].map(identifier => ({ ...person, identifier })),
      total: 2,
    } as unknown as Parameters<typeof toGraduationPending>[0];
    const pending = toGraduationPending(wire);
    expect(pending.users.map(user => user.identifier)).toEqual(['ana']);
    expect(pending.total).toBe(1);
  });

  it('sorts by the stored field name and searches for what was typed', () => {
    expect(usersQuery({ sortBy: 'createdAt', search: 'a+b c', isActive: undefined })).toBe(
      '?search=a%5C%2Bb%20c&sortBy=metadata.created_at'
    );
  });

  it('draws each stage as its true share, and a zero as nothing', () => {
    const stages = pipelineStages({
      registeredTotal: 200,
      registeredActive: 100,
      hostedTotal: 50,
      graduatingCount: 0,
      stewardCount: 1,
    });
    expect(stages.map(stage => stage.share)).toEqual([0.5, 0.25, 0, 0.005]);
  });
});
