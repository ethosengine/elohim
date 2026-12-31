import { ago, count, formatBytes } from './plain-words';

describe('plain words', () => {
  it('writes a size in the unit a person would use', () => {
    expect(formatBytes(294_465_660)).toBe('294 MB');
    expect(formatBytes(3_936_686_497_792)).toBe('3.9 TB');
    expect(formatBytes('9500000')).toBe('9.5 MB');
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(-1_400_000_000)).toBe('-1.4 GB');
  });

  it('does not write an unmeasured size as zero', () => {
    for (const missing of [null, undefined, '', 'x']) {
      expect(formatBytes(missing)).toBe('not measured');
    }
  });

  it('counts and dates in words', () => {
    expect(count(1, 'device')).toBe('1 device');
    expect(count(3, 'device')).toBe('3 devices');
    expect(ago(20_000)).toBe('just now');
    expect(ago(240_000)).toBe('4 minutes ago');
    expect(ago(3_600_000)).toBe('1 hour ago');
    expect(ago(3 * 86_400_000)).toBe('3 days ago');
  });
});
