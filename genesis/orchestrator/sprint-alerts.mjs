// Transient projections only. No acknowledgement, claim, carry or gate admission.
export function stationAlerts(sprint, previous) {
  const prior = new Map(previous?.stations.map(s => [s.address, s]));
  const items = [];
  for (const station of sprint.stations) {
    const { address, action, waitingOn } = station;
    const before = prior.get(address);
    const latest = station.contributions.find(c => c.latest);
    const earlier = before?.contributions.find(c => c.latest);
    const owner = latest?.session ?? latest?.provider;
    const priority = address.startsWith('sprint-lands-each-closure-once/') ? 0 : station.activeHabit ? 1 : 2;
    function add(kind, summary, actionable = true) {
      items.push({ id: kind + '/' + address, kind, address, priority, owner, actionable,
        summary: address + ' · ' + summary + (owner ? ' · ' + owner : '') });
    }
    if (action === 'revalidate') add('revalidate', 'revalidate the stale claim or evidence');
    if (action === 'review') add('review', 'inspect submitted evidence for review');
    if (!before) continue;
    // Crossing is testimony. It cannot fulfil a local dependency.
    const peers = station.peers.filter(peer => peer.bound && peer.lines.length &&
      !before.peers.some(old => old.bound && old.store === peer.store && old.device === peer.device &&
        JSON.stringify(old.lines) === JSON.stringify(peer.lines)));
    if (peers.length) add('peer-update', peers.map(peer =>
      peer.device.slice(-10) + ' reported ' + peer.lines.join(', ')).join(' · '), false);
    if (action === 'accepted' && before.action !== action) add('accepted', 'accepted', false);
    if (action === 'available' && before.action === 'blocked' && before.waitingOn.length && !waitingOn.length) {
      add('unblocked', 'available after ' + before.waitingOn.join(', '));
    }
    if (before.freshClaim && !station.freshClaim && action === 'coordinate'
        && station.peers.some(p => p.bound && p.claimed && before.peers.some(q =>
          q.device === p.device && q.store === p.store && q.bound && q.claimed))) {
      add('check-presence', 'peer freshness lapsed, check ownership before starting');
    }
    if (action === 'claimed' && latest?.activity === 'unobserved' && owner &&
        earlier?.session === latest.session && ['working','idle','waiting'].includes(earlier?.activity)) {
      add('check-presence', 'claim remains, contributor no longer observed');
    }
  }
  return items.sort((a, b) => a.priority - b.priority || a.address.localeCompare(b.address));
}

export function collaboration(sprint, builds, previous) {
  const stations = stationAlerts(sprint, previous?.sprint);
  const items = [...builds.items.filter(b => !b.historical), ...stations];
  if (!previous) return { items, changes: [] };
  const seen = new Map(previous.builds.items.map(item => [item.id, item]));
  const changes = builds.items.filter(item => {
    const old = seen.get(item.id);
    if (!old) return !item.historical || item.kind === 'use';
    if (old.historical && item.historical) return false;
    return old.kind !== item.kind;
  });
  for (const item of stations) {
    const before = previous.sprint.stations.find(s => s.address === item.address);
    if ((item.kind === 'review' || item.kind === 'revalidate') && before?.action === item.kind) {
      const evidence = rows => rows.find(s => s.address === item.address)?.contributions
        .find(c => c.latest)?.evidence;
      const old = evidence(previous.sprint.stations);
      const current = evidence(sprint.stations);
      if (['commitment', 'fulfillments', 'technical_reviews', 'acceptance_records'].every(
        field => JSON.stringify(old?.[field]) === JSON.stringify(current?.[field]))) continue;
    }
    changes.push(item);
  }
  return { items, changes };
}

// Project receipts independently of activity. An estimate, a peer claim or an
// unrelated green build cannot make a station ready.
export function evidence({ sprint, unavailable, recovery }) {
  const items = [];
  for (const station of sprint.stations) {
    const { address, action, waitingOn } = station;
    if (action === 'accepted') continue;
    const latest = station.contributions.find(c => c.latest);
    const peerReviews = station.peerReviews ?? [];
    const receipts = [...new Set([...(latest?.evidence?.fulfillments ?? []), ...peerReviews])];
    const linked = address === 'sprint-lands-each-closure-once/F4-ask' ||
      address === 'sprint-lands-each-closure-once/K7-F1r';
    const landings = (sprint.landings ?? []).filter(row =>
      row.stations.some(s => s.address === address) || (linked && row.state === 'verified-sibling-reuse'));
    const verified = landings.filter(r => r.state === 'verified-sibling-reuse');
    const roll = address === 'push-delivers-within-budget/K3' && recovery;
    if (roll) receipts.push('elohim-edge/dev#' + roll.build);
    if (linked) receipts.push(...verified.map(r => r.use));
    const localReview = action === 'review' && !latest?.evidence?.technical_reviews?.length;
    const candidate = (peerReviews.length || roll || (linked && verified.length)) &&
      ['available', 'claimed', 'coordinate'].includes(action);
    const ready = !waitingOn.length && receipts.length > 0 && (localReview || Boolean(candidate));
    const responsibility = waitingOn.length ? 'Waiting on ' + waitingOn.join(', ') :
      ready ? 'Technical review required. Acceptance remains separate.' :
        action === 'review' ? 'Check review outcome and acceptance' : action;
    const requirement = station.verify || station.title;
    items.push({ kind: 'evidence', address, requirement, receipts, ready, responsibility, landings,
      peers: station.peers.filter(p => p.bound), recovery: roll || undefined,
      summary: [address, responsibility, requirement, ...receipts,
        ...landings.map(r => [r.state, r.project, r.commit, r.closure, r.produce, r.use, r.settlement,
          r.producerSeconds == null ? 'producer time unmeasured' : r.producerSeconds + ' producer seconds',
          'savings unmeasured'].filter(Boolean).join(' '))].join(' · ') });
  }
  return { kind: 'evidence', items, unavailable, landings: sprint.landings ?? [] };
}
