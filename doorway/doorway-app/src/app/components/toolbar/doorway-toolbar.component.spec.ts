import { Component, signal } from '@angular/core';
import { TestBed, type ComponentFixture } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';

import type { ReadResult } from '../../core/read/read';
import type { DoorwayHealth } from '../../models/doorway.model';
import { AuthStateService } from '../../services/auth-state.service';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import { DoorwayToolbarComponent } from './doorway-toolbar.component';

@Component({ template: '' })
class PageStub {}

describe('DoorwayToolbarComponent', () => {
  let fixture: ComponentFixture<DoorwayToolbarComponent>;
  let answer: (health: ReadResult<DoorwayHealth>) => void;

  const offered = () =>
    [...(fixture.nativeElement as HTMLElement).querySelectorAll('a')].map(a =>
      a.textContent?.trim()
    );

  beforeEach(async () => {
    TestBed.configureTestingModule({
      providers: [
        provideRouter([{ path: '**', component: PageStub }]),
        {
          provide: AuthStateService,
          useValue: { isLoading: signal(false), isAuthenticated: signal(false) },
        },
        {
          provide: DoorwayAdminService,
          useValue: { getHealth: () => new Promise(resolve => (answer = resolve)) },
        },
      ],
    });
    fixture = TestBed.createComponent(DoorwayToolbarComponent);
    await TestBed.inject(Router).navigateByUrl('/');
    await fixture.whenStable();
  });

  it.each(['/login?login_hint=ada', '/register'])('leaves %s to its own links', async address => {
    await TestBed.inject(Router).navigateByUrl(address);
    await fixture.whenStable();
    expect(offered()).toEqual(['Doorway']);
  });

  it('stops offering an account once the doorway says it takes no new ones', async () => {
    expect(offered()).toContain('Create an account');

    answer({ kind: 'ok', value: { status: 'online', registrationOpen: false } });
    await vi.waitFor(() => expect(offered()).not.toContain('Create an account'));
    expect(offered()).toContain('Sign in');
  });

  it('keeps offering an account when the doorway does not say', async () => {
    answer({ kind: 'failed', status: 503 });
    await new Promise(resolve => setTimeout(resolve));
    await fixture.whenStable();
    expect(offered()).toContain('Create an account');
  });
});
