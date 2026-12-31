import { TestBed } from '@angular/core/testing';

import { vi } from 'vitest';

import { AuthService } from '../../../../services';

import { ProfileDoorwaysSectionComponent } from './profile-doorways-section.component';

describe('ProfileDoorwaysSectionComponent', () => {
  const HOME = 'https://home.example';
  let section: ProfileDoorwaysSectionComponent;

  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [
        {
          provide: AuthService,
          useValue: { token: () => 'adams-token', wasIssuedBy: (url: string) => url === HOME },
        },
      ],
    });
    section = TestBed.createComponent(ProfileDoorwaysSectionComponent).componentInstance;
    vi.spyOn(globalThis, 'open').mockReturnValue(null);
    vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      json: async () => ({ sessionToken: 'pass' }),
    } as Response);
  });

  afterEach(() => vi.restoreAllMocks());

  it('carries the sign-in over to the doorway that issued it', async () => {
    await section.visitDoorway(HOME);

    expect(globalThis.open).toHaveBeenCalledWith(
      `${HOME}/threshold?session_token=pass`,
      '_blank',
      'noopener'
    );
  });

  it('never sends the sign-in to another doorway', async () => {
    await section.visitDoorway('https://other.example');

    expect(globalThis.fetch).not.toHaveBeenCalled();
    expect(globalThis.open).toHaveBeenCalledWith(
      'https://other.example/threshold',
      '_blank',
      'noopener'
    );
  });
});
