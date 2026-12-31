import { reachLevelName } from './doorway.model';

describe('Doorway Model Helpers', () => {
  describe('reachLevelName()', () => {
    it('should return "Private" for level 0', () => {
      expect(reachLevelName(0)).toBe('Private');
    });

    it('should return "Invited" for level 1', () => {
      expect(reachLevelName(1)).toBe('Invited');
    });

    it('should return "Local" for level 2', () => {
      expect(reachLevelName(2)).toBe('Local');
    });

    it('should return "Neighborhood" for level 3', () => {
      expect(reachLevelName(3)).toBe('Neighborhood');
    });

    it('should return "Municipal" for level 4', () => {
      expect(reachLevelName(4)).toBe('Municipal');
    });

    it('should return "Bioregional" for level 5', () => {
      expect(reachLevelName(5)).toBe('Bioregional');
    });

    it('should return "Regional" for level 6', () => {
      expect(reachLevelName(6)).toBe('Regional');
    });

    it('should return "Commons" for level 7', () => {
      expect(reachLevelName(7)).toBe('Commons');
    });

    it('should return fallback for invalid level', () => {
      expect(reachLevelName(8)).toBe('Level 8');
      expect(reachLevelName(99)).toBe('Level 99');
      expect(reachLevelName(-1)).toBe('Level -1');
    });
  });
});
