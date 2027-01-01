import { DatePipe } from '@angular/common';
import {
  CUSTOM_ELEMENTS_SCHEMA,
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  afterNextRender,
  afterRenderEffect,
  computed,
  effect,
  inject,
  signal,
  untracked,
  viewChild,
  viewChildren,
} from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { anyAnswered, type ReadOptions } from '../../core/read/read';
import type { CapabilitiesResponse } from '../../models/doorway.model';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import { ReadNoticeComponent } from '../shared/read-notice.component';
import type { DashboardTab } from './tabs/dashboard-tab';
import { FederationTabComponent } from './tabs/federation-tab.component';
import { GraduationTabComponent } from './tabs/graduation-tab.component';
import { NodesTabComponent } from './tabs/nodes-tab.component';
import { OverviewTabComponent } from './tabs/overview-tab.component';
import { PipelineTabComponent } from './tabs/pipeline-tab.component';
import { UsersTabComponent } from './tabs/users-tab.component';

/** A live tab is read again by itself every REREAD_MS. */
const TABS = [
  { key: 'overview', label: 'Overview', live: true },
  { key: 'nodes', label: 'Connections', live: true },
  { key: 'users', label: 'People', live: false },
  { key: 'federation', label: 'Other doorways', live: false },
] as const;

/**
 * Places inside a tab that have an address of their own (?tab=pipeline) and a link on the tab
 * `linkedOn`. The element that a place opens at has the id `dashboard-<key>`.
 */
const PLACES = [
  { key: 'resources', tab: 'overview', linkedOn: 'overview', label: 'The machine it runs on' },
  {
    key: 'topology',
    tab: 'nodes',
    linkedOn: 'overview',
    label: 'What this doorway does not check yet',
  },
  { key: 'pipeline', tab: 'users', linkedOn: 'users', label: 'Accounts by stage' },
  { key: 'graduation', tab: 'users', linkedOn: 'users', label: 'Moving to their own node' },
] as const;

type Tab = (typeof TABS)[number];
type Place = (typeof PLACES)[number];

const REREAD_MS = 30_000;

/**
 * Which parts the doorway found when it started, not whether they work now. The answer's
 * `federation` is left out: it repeats `nats` and says nothing about other doorways.
 */
const SET_UP: readonly { key: keyof CapabilitiesResponse; label: string }[] = [
  { key: 'orchestrator', label: 'Orchestrator' },
  { key: 'conductorPool', label: 'Conductor pool' },
  { key: 'nats', label: 'NATS message bus' },
];

/**
 * This doorway's figures: the header, the tabs and Refresh. A tab is made of one or more parts;
 * everything a part shows, and every read it makes, is its own. The dashboard only tells the
 * parts of the open tab when to read.
 */
@Component({
  selector: 'app-doorway-dashboard',
  imports: [
    DatePipe,
    FederationTabComponent,
    GraduationTabComponent,
    NodesTabComponent,
    OverviewTabComponent,
    PipelineTabComponent,
    ReadNoticeComponent,
    RouterLink,
    UsersTabComponent,
  ],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './doorway-dashboard.component.html',
  styleUrl: './doorway-dashboard.component.scss',
})
export class DoorwayDashboardComponent {
  private readonly injector = inject(Injector);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  private readonly query = toSignal(this.route.queryParamMap);

  readonly tabs = TABS;
  private readonly asked = computed(() => this.query()?.get('tab'));
  private readonly askedPlace = computed(() => PLACES.find(place => place.key === this.asked()));
  /** The open tab lives in the address (?tab=nodes), so a reload and Back keep it. */
  readonly activeTab = computed<Tab>(() => {
    const key = this.askedPlace()?.tab ?? this.asked();
    return TABS.find(tab => tab.key === key) ?? TABS[0];
  });
  readonly links = computed(() => PLACES.filter(place => place.linkedOn === this.activeTab().key));
  /** What the open tab is made of. Each part reads for itself. */
  private readonly parts = viewChildren<DashboardTab>('part');
  private readonly tabStrip = viewChild.required<ElementRef<HTMLElement>>('tabStrip');

  private readonly admin = inject(DoorwayAdminService);
  readonly capabilities = this.admin.capabilities;
  readonly setUp = computed(() => {
    const known = this.capabilities.value();
    return known ? SET_UP.map(part => ({ ...part, enabled: known[part.key] })) : [];
  });

  /** When the doorway last answered something the open tab asked. */
  readonly checkedAt = signal<Date | null>(null);
  /** A person pressed Refresh and is waiting. The timer does not set it. */
  readonly refreshing = signal(false);

  constructor() {
    void this.admin.whenCapabilitiesKnown();

    effect(() => {
      const parts = this.parts();
      untracked(() => {
        this.checkedAt.set(null);
        if (parts.length > 0) void this.readFirst(parts);
      });
    });

    // Once the tab that holds it is drawn, go to the place that was asked for.
    afterRenderEffect(() => {
      const place = this.askedPlace();
      if (place && this.parts().length > 0) this.goTo(place);
    });

    // On a phone the strip is wider than the screen: keep the open tab in view.
    afterRenderEffect(() => {
      const strip = this.tabStrip().nativeElement;
      const tab = strip.children[TABS.indexOf(this.activeTab())] as HTMLElement;
      strip.scrollLeft = tab.offsetLeft - (strip.clientWidth - tab.offsetWidth) / 2;
    });

    const timer = setInterval(() => {
      if (!this.activeTab().live || document.hidden) return;
      void this.read(this.parts(), { timer: true });
    }, REREAD_MS);
    inject(DestroyRef).onDestroy(() => clearInterval(timer));
  }

  async refresh(): Promise<void> {
    if (this.refreshing()) return;
    this.refreshing.set(true);
    await this.capabilities.load({ asked: true });
    await this.read(this.parts(), { asked: true });
    this.refreshing.set(false);
  }

  open(tab: Tab, replaceUrl = false): void {
    void this.router.navigate([], {
      relativeTo: this.route,
      queryParams: { tab: tab.key === 'overview' ? null : tab.key },
      queryParamsHandling: 'merge',
      replaceUrl,
    });
  }

  /** Arrow keys, Home and End move along the tabs, as a tablist promises. */
  onTabKey(event: KeyboardEvent, index: number): void {
    const target: Record<string, number> = {
      ArrowRight: (index + 1) % TABS.length,
      ArrowLeft: (index + TABS.length - 1) % TABS.length,
      Home: 0,
      End: TABS.length - 1,
    };
    const next = target[event.key];
    if (next === undefined) return;
    event.preventDefault();
    const button = (event.currentTarget as HTMLElement).parentElement?.children[next];
    (button as HTMLElement | undefined)?.focus();
    this.open(TABS[next], true);
  }

  /** A link to a place the address already names does not navigate, so it goes there itself. */
  onLink(place: Place): void {
    if (this.askedPlace() === place) this.goTo(place);
  }

  /** Show a place and move the keyboard there. A closed one is opened. */
  private goTo(place: Place): void {
    const at = document.getElementById(`dashboard-${place.key}`);
    if (!at) return;
    if (at instanceof HTMLDetailsElement) at.open = true;
    (at.querySelector('summary') ?? at).focus({ preventScroll: true });
    at.scrollIntoView({ behavior: 'instant' });
  }

  /** What is above a place grows as its answers arrive: keep the place in view if still there. */
  private async readFirst(parts: readonly DashboardTab[]): Promise<void> {
    await this.read(parts);
    const place = this.askedPlace();
    const at = place && document.getElementById(`dashboard-${place.key}`);
    if (!at?.contains(document.activeElement)) return;
    afterNextRender(() => at.scrollIntoView({ behavior: 'instant' }), { injector: this.injector });
  }

  private async read(parts: readonly DashboardTab[], options?: ReadOptions): Promise<void> {
    const answered = await anyAnswered(parts.map(part => part.refresh(options)));
    if (answered && parts === this.parts()) this.checkedAt.set(new Date());
  }
}
