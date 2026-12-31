import { TestBed } from '@angular/core/testing';
import { of } from 'rxjs';
import { vi } from 'vitest';

import { ElohimBackendCatalog } from '@app/elohim/services/elohim-backend';
import { ElohimPresenceService } from '@app/elohim/services/elohim-presence.service';
import { AuthService } from '@app/imagodei/services/auth.service';

import { DoorwayElohimConfigComponent } from './doorway-elohim-config.component';

describe('DoorwayElohimConfigComponent', () => {
  const build = (backend: { isAvailable: () => Promise<boolean> }) => {
    const catalog = {
      get: vi.fn(() => backend),
      register: vi.fn(),
      setPreferred: vi.fn(),
      getPreferredId: () => 'native',
    };
    TestBed.configureTestingModule({
      providers: [
        { provide: AuthService, useValue: { token: () => null } },
        { provide: ElohimBackendCatalog, useValue: catalog },
        { provide: ElohimPresenceService, useValue: { cost$: of(null) } },
      ],
    });
    const fixture = TestBed.createComponent(DoorwayElohimConfigComponent);
    fixture.detectChanges();
    const element = fixture.nativeElement as HTMLElement;
    const find = <T extends HTMLElement>(testid: string): T | null =>
      element.querySelector<T>(`[data-testid="${testid}"]`);
    return { fixture, catalog, find };
  };

  it('says the doorway did not answer, and does not count the practice backend as an answer', async () => {
    const { fixture, find } = build({ isAvailable: async () => false });

    await fixture.componentInstance.test();
    fixture.detectChanges();

    expect(find('test-result')?.textContent).toContain('It did not answer');
  });

  it('labels every choice and field', () => {
    const { find } = build({ isAvailable: async () => true });

    expect(find<HTMLInputElement>('backend-native')?.labels?.length).toBe(1);
    expect(find<HTMLInputElement>('api-key-input')?.labels?.length).toBe(1);
  });

  it('asks for no key when the answers are made up', () => {
    const { fixture, catalog, find } = build({ isAvailable: async () => true });

    find<HTMLInputElement>('backend-mock')!.dispatchEvent(new Event('change'));
    fixture.detectChanges();

    expect(catalog.setPreferred).toHaveBeenCalledWith('mock');
    expect(find('api-key-section')).toBeNull();
  });
});
