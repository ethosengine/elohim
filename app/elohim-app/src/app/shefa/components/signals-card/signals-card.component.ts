import {
  ChangeDetectionStrategy,
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  inject,
  OnInit,
  signal,
} from '@angular/core';

import 'elohim-core/register';

import { ResilienceService } from '@elohim/service/public-api';

import type { PlacementGapView } from '@app/generated/placement-gap-view';

type GapKind = PlacementGapView['gapKind'];

/** Where content has fewer homes than it asked for, and what would help. */
@Component({
  selector: 'app-signals-card',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './signals-card.component.html',
  styleUrls: ['./signals-card.component.scss'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SignalsCardComponent implements OnInit {
  private readonly resilience = inject(ResilienceService);

  readonly gaps = signal<PlacementGapView[]>([]);
  readonly state = signal<'loading' | 'could-not-load' | 'loaded'>('loading');
  readonly totalGaps = computed(() => this.gaps().length);

  ngOnInit(): void {
    this.load();
  }

  load(): void {
    if (this.state() !== 'loaded') this.state.set('loading');
    this.resilience.listPlacementGaps().subscribe({
      next: ({ items }) => {
        this.gaps.set(items);
        this.state.set('loaded');
      },
      error: () => {
        // What was read before is still the newest answer there is.
        if (this.state() !== 'loaded') this.state.set('could-not-load');
      },
    });
  }

  byKind(kind: GapKind): PlacementGapView[] {
    return this.gaps().filter(g => g.gapKind === kind);
  }
}
