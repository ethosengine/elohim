/**
 * Epic Domain Discovery Instrument Tests
 *
 * What a person's answers come to: the domain they lead to, and the breakdown.
 */

import { isIconName } from 'elohim-core/icons';

import {
  EPIC_DOMAIN_INSTRUMENT_CONFIG,
  EPIC_DOMAIN_RESULT_TYPES,
  EPIC_DOMAIN_SUBSCALES,
  findPrimaryEpicDomain,
  sortEpicDomainsByScore,
} from './epic-domain.instrument';

import type { AggregatedReflection } from '../../content-io/plugins/sophia/sophia-element-loader';

interface Reading {
  primaryType: { typeId: string; typeName: string; description?: string };
}

const interpret = (normalizedScores: Record<string, number>): Reading | null =>
  EPIC_DOMAIN_INSTRUMENT_CONFIG.interpret!({
    normalizedScores,
  } as AggregatedReflection) as Reading | null;

describe('Epic Domain Discovery Instrument', () => {
  it('has a described result for every domain, under the same name', () => {
    const named = (list: { id: string; name: string }[]): string[][] =>
      list.map(({ id, name }) => [id, name]);
    expect(named(EPIC_DOMAIN_RESULT_TYPES)).toEqual(named(EPIC_DOMAIN_SUBSCALES));
    for (const result of EPIC_DOMAIN_RESULT_TYPES) expect(result.description).toBeTruthy();
  });

  it('draws every domain with an icon the face has and a colour from the palette', () => {
    for (const domain of EPIC_DOMAIN_SUBSCALES) {
      expect(isIconName(domain.icon), `${domain.id}: ${domain.icon}`).toBe(true);
      expect(domain.color).toMatch(/^var\(--el-[a-z-]+\)$/);
    }
  });

  it('names the domain with the highest score', () => {
    const { primaryType } = interpret({
      care: 0.95,
      governance: 0.5,
      economic: 0.4,
    })!;
    expect(primaryType.typeId).toBe('care');
    expect(primaryType.typeName).toBe('Value Scanner');
    expect(primaryType.description).toContain('care work');
  });

  it('names no domain when nothing was answered', () => {
    expect(interpret({})).toBeNull();
    expect(findPrimaryEpicDomain({})).toBeNull();
  });

  it('finds the leading domain, and the first named of a tie', () => {
    expect(findPrimaryEpicDomain({ governance: 45, care: 38, economic: 42 })).toMatchObject({
      id: 'governance',
      name: 'AI Constitutional',
      score: 45,
    });
    expect(findPrimaryEpicDomain({ social: 50, care: 50 })?.id).toBe('social');
  });

  it('orders every domain by score, with its share of the whole', () => {
    const sorted = sortEpicDomainsByScore({
      governance: 45,
      care: 15,
      economic: 30,
      public: 10,
    });
    expect(sorted.map(({ id, percent }) => [id, percent])).toEqual([
      ['governance', 45],
      ['economic', 30],
      ['care', 15],
      ['public', 10],
      ['social', 0],
    ]);
  });

  it('gives no domain a share when every score is zero', () => {
    const sorted = sortEpicDomainsByScore({});
    expect(sorted).toHaveLength(5);
    for (const domain of sorted) expect(domain.percent).toBe(0);
  });
});
