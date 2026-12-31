import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';

import { of, throwError } from 'rxjs';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { StorageApiService } from '@app/elohim/services/storage-api.service';
import { RequestFailure } from '@app/elohim/utils/request-failure';

import { AVODAH_ROUTES } from './avodah.routes';

const ADA = { humanId: 'human-ada', agentPubKey: null, displayName: 'Ada' };
const GARDEN = {
  id: 'garden',
  contentType: 'work-project',
  title: 'The garden',
  description: 'Beds and paths',
  metadata: {},
  tags: [],
};
const story = (id: string, title: string, metadata: object) => ({
  id,
  contentType: 'work-story',
  title,
  description: '',
  metadata: { projectId: 'garden', ...metadata },
  tags: [],
});
const STORIES = [
  story('water', 'Water the beds', { status: 'todo', cadence: { interval: 'daily' } }),
  story('fence', 'Mend the fence', { status: 'review', priority: 'high', assigneeId: 'human-ada' }),
];

describe('Avodah pages', () => {
  const storage = {
    getContents: vi.fn(),
    getContent: vi.fn(),
    getRelationships: vi.fn(),
    updateContent: vi.fn(),
    createContent: vi.fn(),
    createEconomicEvent: vi.fn(),
  };
  const person = signal<typeof ADA | null>(ADA);
  let harness: RouterTestingHarness;
  let page: HTMLElement;

  const settle = async () => {
    await harness.fixture.whenStable();
    harness.detectChanges();
  };
  const open = async (address: string) => {
    await harness.navigateByUrl(address);
    await settle();
  };
  const at = <T extends HTMLElement>(testid: string) =>
    page.querySelector<T>(`[data-testid="${testid}"]`);
  const choose = async (select: HTMLSelectElement | null | undefined, value: string) => {
    if (!select) throw new Error('There is no such choice on the page.');
    select.value = value;
    select.dispatchEvent(new Event('change'));
    await settle();
  };
  const laneOf = (title: string) =>
    [...page.querySelectorAll('section')]
      .find(lane => lane.textContent?.includes(title))
      ?.querySelector('h2')
      ?.firstChild?.textContent?.trim();
  const notice = () => at('work-notice')?.textContent;

  beforeEach(async () => {
    person.set(ADA);
    storage.getContents
      .mockReset()
      .mockImplementation(({ contentType }: { contentType: string }) =>
        of(contentType === 'work-project' ? [GARDEN] : STORIES)
      );
    storage.getContent.mockReset().mockReturnValue(of(GARDEN));
    storage.getRelationships.mockReset().mockReturnValue(of([]));
    storage.updateContent.mockReset().mockReturnValue(of({}));
    storage.createEconomicEvent.mockReset().mockReturnValue(of({}));
    TestBed.configureTestingModule({
      providers: [
        // The real pages, without the frame and the sign-in guard around them.
        provideRouter(
          (AVODAH_ROUTES[0].children ?? []).map(route => ({ ...route, canActivate: [] }))
        ),
        { provide: StorageApiService, useValue: storage },
        {
          provide: SignedInPersonService,
          useValue: {
            person,
            humanId: () => person()?.humanId ?? null,
            isSignedIn: () => person() !== null,
            require: () => ADA,
          },
        },
      ],
    });
    harness = await RouterTestingHarness.create();
    page = harness.fixture.nativeElement as HTMLElement;
  });

  it.each([
    ['/', 'Avodah', 'Mend the fence'],
    ['/projects', 'Projects', 'The garden'],
    ['/projects/garden/board', 'The garden', 'Mend the fence'],
    ['/projects/garden/backlog', 'The garden', 'Mend the fence'],
    ['/projects/garden/tasks', 'The garden', 'Water the beds'],
    ['/projects/garden/stories/fence', 'Mend the fence', 'In review'],
  ])('%s shows what it loaded, under one heading', async (address, heading, text) => {
    await open(address);
    expect([...page.querySelectorAll('h1')].map(h => h.textContent?.trim())).toEqual([heading]);
    expect(page.textContent).toContain(text);
    expect(page.querySelector('elohim-state-panel[state="loading"]')).toBeNull();
  });

  it('tells a failed read, no projects and a visitor apart', async () => {
    const said = () => page.querySelector('elohim-state-panel h2')?.textContent;

    storage.getContents.mockReturnValue(throwError(() => new RequestFailure('down', 503)));
    await open('/projects');
    expect(page.querySelector('elohim-state-panel')?.getAttribute('state')).toBe('could-not-load');

    storage.getContents.mockReturnValue(of([]));
    page.querySelector('elohim-state-panel')?.dispatchEvent(new CustomEvent('retry'));
    await settle();
    expect(said()).toBe('No projects yet');

    person.set(null);
    await settle();
    expect(page.querySelector('elohim-state-panel')?.getAttribute('state')).toBe('not-permitted');
    expect(said()).toBe('Sign in to see your projects');
    expect(page.querySelector('elohim-state-panel a')?.getAttribute('href')).toBe(
      '/identity/login?returnUrl=%2Fprojects'
    );
  });

  it('moves a story from the board without dragging, and keeps the focus on it', async () => {
    document.body.append(harness.fixture.nativeElement);
    await open('/projects/garden/board');
    await choose(page.querySelector<HTMLSelectElement>('#move-water'), 'in-progress');
    expect(laneOf('Water the beds')).toBe('In progress');
    expect(storage.updateContent).toHaveBeenCalledWith('water', {
      metadata: { status: 'in-progress' },
    });
    expect(document.activeElement?.id).toBe('move-water');
  });

  it('puts a story back and says so when the move is not saved', async () => {
    await open('/projects/garden/board');
    storage.updateContent.mockReturnValue(throwError(() => new RequestFailure('down', 503)));
    await choose(page.querySelector<HTMLSelectElement>('#move-water'), 'done');
    expect(laneOf('Water the beds')).toBe('To do');
    expect(notice()).toContain('not saved');
    expect(storage.createEconomicEvent).not.toHaveBeenCalled();
  });

  it.each([
    ['/projects/garden/board', '#move-fence'],
    ['/projects/garden/stories/fence', '[data-testid="status-select"]'],
  ])('finishing a story from %s records the same work', async (address, select) => {
    await open(address);
    await choose(page.querySelector<HTMLSelectElement>(select), 'done');
    expect(storage.createEconomicEvent).toHaveBeenCalledTimes(1);
    expect(storage.createEconomicEvent).toHaveBeenCalledWith(
      expect.objectContaining({ action: 'work', provider: 'human-ada', contentId: 'fence' })
    );
  });

  it('says so when a story is finished but the work could not be recorded', async () => {
    await open('/projects/garden/board');
    storage.createEconomicEvent.mockReturnValue(throwError(() => new RequestFailure('no', 400)));
    await choose(page.querySelector<HTMLSelectElement>('#move-fence'), 'done');
    expect(laneOf('Mend the fence')).toBe('Done');
    expect(notice()).toContain('could not be recorded');
  });

  it('does not record work that was given to someone else as your own', async () => {
    storage.getContents.mockReturnValue(
      of([story('gate', 'Paint the gate', { status: 'todo', assigneeId: 'human-eve' })])
    );
    await open('/projects/garden/board');
    await choose(page.querySelector<HTMLSelectElement>('#move-gate'), 'done');
    expect(storage.createEconomicEvent).not.toHaveBeenCalled();
    expect(notice()).toContain('someone else');
  });

  it('keeps the words of a new story in the box until it is saved', async () => {
    document.body.append(harness.fixture.nativeElement);
    await open('/projects/garden/board');
    at('add-story-btn')?.click();
    await settle();
    const box = at<HTMLInputElement>('add-story-input');
    expect(document.activeElement).toBe(box);

    const send = async () => {
      box?.form?.dispatchEvent(new Event('submit', { cancelable: true }));
      await settle();
    };
    if (box) box.value = 'Sow the peas';
    storage.createContent.mockReturnValue(throwError(() => new RequestFailure('down', 503)));
    await send();
    expect(at<HTMLInputElement>('add-story-input')?.value).toBe('Sow the peas');
    expect(notice()).toContain('not added');

    const peas = of(story('peas', 'Sow the peas', { status: 'backlog' }));
    storage.createContent.mockReturnValue(peas);
    storage.getContent.mockReturnValue(peas);
    await send();
    expect(storage.getContent).toHaveBeenLastCalledWith('peas');
    expect(laneOf('Sow the peas')).toBe('Backlog');
    expect(notice()).toContain('was added');
    expect(document.activeElement).toBe(at('add-story-btn'));
  });

  it.each([
    ['is held back', () => of(null)],
    ['cannot be read', () => throwError(() => new RequestFailure('down', 503))],
  ])('does not call a new story added when it %s afterwards', async (_why, answer) => {
    await open('/projects/garden/board');
    at('add-story-btn')?.click();
    await settle();
    const box = at<HTMLInputElement>('add-story-input');
    if (box) box.value = 'Sow the peas';
    storage.createContent.mockReturnValue(of(story('peas', 'Sow the peas', { status: 'backlog' })));
    storage.getContent.mockImplementation(answer);
    box?.form?.dispatchEvent(new Event('submit', { cancelable: true }));
    await settle();

    expect(notice()).toContain('was sent, but it cannot be shown here yet');
    expect(notice()).not.toContain('added');
    expect(laneOf('Sow the peas')).toBeUndefined();
    // It was taken, so the box closes: sending it again would make a second one.
    expect(at('add-story-input')).toBeNull();
  });

  it('narrows the backlog, and offers every story again when nothing matches', async () => {
    await open('/projects/garden/backlog');
    await choose(at<HTMLSelectElement>('filter-status'), 'done');
    expect(at('backlog-row')).toBeNull();
    const all = [...page.querySelectorAll('button')].find(b => b.textContent?.includes('Show all'));
    all?.click();
    await settle();
    expect(page.querySelectorAll('[data-testid="backlog-row"]')).toHaveLength(2);
    expect(at<HTMLSelectElement>('filter-status')?.value).toBe('');
  });

  it.each(['/projects/gone/board', '/projects/garden/stories/gone'])(
    '%s says there is nothing there to open',
    async address => {
      storage.getContent.mockImplementation((id: string) => of(id === 'garden' ? GARDEN : null));
      await open(address);
      expect(page.textContent).toContain('here for you to open');
    }
  );
});
