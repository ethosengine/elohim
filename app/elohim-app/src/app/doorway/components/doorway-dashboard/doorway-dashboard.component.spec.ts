import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed, fakeAsync, tick } from '@angular/core/testing';

import { DoorwayDashboardComponent } from './doorway-dashboard.component';

const HEALTH = '/admin/self-healing';
const MACHINE = '/admin/resources';

/** The parts of self_healing.rs `SelfHealingView` the page reads. */
const health = (...statuses: string[]) => ({
  peers: statuses.map((status, i) => ({ peer: `conductor-${i}`, status, lastSeen: null })),
});

/** admin.rs `ResourceSummary`, as alpha sends it: what is in use is a fixed 0. */
const machine = {
  cpu: { total: 2, used: 0, available: 2, utilizationPercent: 0 },
  memory: { total: 14, used: 0, available: 14, utilizationPercent: 0 },
  storage: { totalTb: 0, usedTb: 0, availableTb: 0, utilizationPercent: 0, custodiedContentGb: 0 },
  bandwidth: { totalMbps: 1000, activeConnections: 0, avgBandwidthPerConnectionMbps: 0 },
  cache: { entries: 3, hits: 160, misses: 55, hitRate: 74.4186 },
};

describe('DoorwayDashboardComponent', () => {
  let fixture: ComponentFixture<DoorwayDashboardComponent>;
  let http: HttpTestingController;

  beforeEach(() => {
    TestBed.configureTestingModule({
      imports: [DoorwayDashboardComponent],
      providers: [provideHttpClient(), provideHttpClientTesting()],
    });
    http = TestBed.inject(HttpTestingController);
    fixture = TestBed.createComponent(DoorwayDashboardComponent);
  });

  /** Answer a read, and every retry of it, with a body or with a status. */
  const answer = async (url: string, reply: object | number): Promise<void> => {
    for (let asked = http.match(url); asked.length > 0; asked = http.match(url)) {
      for (const request of asked) {
        if (typeof reply === 'number') request.flush({}, { status: reply, statusText: 'no' });
        else if ('error' in reply) request.flush(reply, { status: 503, statusText: 'no' });
        else request.flush(reply);
      }
    }
    await new Promise(resolve => setTimeout(resolve, 0));
  };

  const page = (): HTMLElement => {
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };
  /** A card's words, each piece of text one space from the next. */
  const card = (heading: string): string => {
    const words = document.createTreeWalker(
      page().querySelector(`[aria-labelledby="${heading}"]`)!,
      NodeFilter.SHOW_TEXT
    );
    let said = '';
    while (words.nextNode()) said += ` ${words.currentNode.textContent}`;
    return said.replace(/\s+/g, ' ').trim();
  };

  const open = async (
    healthReply: object | number,
    machineReply: object | number
  ): Promise<void> => {
    fixture.detectChanges();
    await answer(HEALTH, healthReply);
    await answer(MACHINE, machineReply);
  };

  it('counts only the nodes connected without trouble', async () => {
    await open(health('Healthy', 'Degraded', 'Offline', 'Healthy'), machine);

    expect(card('nodes-heading')).toContain('2 of 4 connected without trouble');
  });

  it('reads nothing from the lists that nothing fills', async () => {
    await open(health('Healthy'), machine);

    http.verify();
  });

  it('shows how much machine there is, and does not pass a fixed 0 off as use', async () => {
    await open(health('Healthy'), { ...machine, memory: { total: 0 } });

    expect(card('machine-heading')).toContain('Processor it may use 2 cores');
    expect(card('machine-heading')).toContain('Memory in the whole machine Not measured');
    expect(card('machine-heading')).toContain('How much of either is in use is not measured.');
  });

  it('works the share out from the counts, so a rate sent as 74.4 is never 7440%', async () => {
    await open(health(), machine);
    expect(card('cache-heading')).toContain('Answered from here 74.4%');

    void fixture.componentInstance.refresh();
    await answer(HEALTH, health());
    await answer(MACHINE, { ...machine, cache: { entries: 0, hits: 0, misses: 0, hitRate: 0 } });
    expect(card('cache-heading')).toContain('Answered from here Not measured');
  });

  it('shows one part when the other has no answer, and says why it has none', async () => {
    await open(health('Healthy'), { error: 'Orchestrator not enabled' });
    expect(card('nodes-heading')).toContain('1 of 1');
    expect(card('machine-heading')).toContain('no orchestrator set up');

    void fixture.componentInstance.refresh();
    await answer(HEALTH, health('Healthy'));
    await answer(MACHINE, 500);
    expect(card('machine-heading')).toContain("We couldn't load this one.");
  });

  it('tells figures that did not arrive from figures it may not show', async () => {
    const state = () => page().querySelector('elohim-state-panel')?.getAttribute('state');
    await open(500, 500);
    expect(state()).toBe('could-not-load');

    void fixture.componentInstance.refresh();
    await answer(HEALTH, 403);
    await answer(MACHINE, 401);
    expect(state()).toBe('not-permitted');
  });

  it('keeps the last figures when a later read fails, and says how old they are', async () => {
    await open(health('Healthy'), machine);

    void fixture.componentInstance.refresh();
    await answer(HEALTH, 500);
    await answer(MACHINE, machine);

    expect(card('nodes-heading')).toContain("We couldn't refresh this. It is from");
    expect(card('nodes-heading')).toContain('1 of 1');
    expect(card('machine-heading')).not.toContain("couldn't");
  });

  it('reads again every 30 seconds, and stops once the person leaves', fakeAsync(() => {
    fixture.detectChanges();
    void answer(HEALTH, health('Healthy'));
    void answer(MACHINE, machine);

    tick(30_000);
    const asked = http.match(HEALTH);
    expect(asked).toHaveLength(1);
    asked[0].flush(health('Healthy'));
    void answer(MACHINE, machine);

    fixture.destroy();
    tick(60_000);
    expect(http.match(HEALTH)).toHaveLength(0);
  }));
});
