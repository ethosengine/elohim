import { TestBed } from '@angular/core/testing';
import { ThemeService } from './theme.service';

describe('ThemeService', () => {
  let service: ThemeService;

  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({});
    service = TestBed.inject(ThemeService);
  });

  it('should be created', () => {
    expect(service).toBeTruthy();
  });

  it('should default to device theme', () => {
    expect(service.getCurrentTheme()).toBe('device');
  });

  it('should cycle through themes', () => {
    service.setTheme('device');
    expect(service.getCurrentTheme()).toBe('device');

    service.cycleTheme();
    expect(service.getCurrentTheme()).toBe('light');

    service.cycleTheme();
    expect(service.getCurrentTheme()).toBe('dark');

    service.cycleTheme();
    expect(service.getCurrentTheme()).toBe('device');
  });

  it('remembers the choice where every bundle on this origin looks for it', () => {
    service.setTheme('dark');
    expect(localStorage.getItem('elohim-theme')).toBe('dark');
  });

  it('puts the choice on the page root, where the shared tokens read it', () => {
    service.setTheme('light');
    expect(document.documentElement.getAttribute('data-theme')).toBe('light');
  });

  it('follows a choice made in another tab', () => {
    service.setTheme('light');
    globalThis.dispatchEvent(
      new StorageEvent('storage', { key: 'elohim-theme', newValue: 'dark' })
    );
    expect(service.getCurrentTheme()).toBe('dark');
    expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
  });
});
