import {
  ChangeDetectionStrategy,
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  inject,
  signal,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { firstValueFrom } from 'rxjs';

import 'elohim-core/register';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { MasteryService } from '@app/lamad/services/mastery.service';

import { CORE_MASTERY_LEVELS } from '../../../generated/schema-enums';
import { SHEFA_PAGE_STYLES } from '../../utils/page-styles';
import { answerFor, readAgain, readForPerson } from '../../utils/signed-in-view';
import { ShefaAnswerComponent } from '../shared/shefa-answer.component';

import type { ContentMasteryView } from '@elohim/storage-client/generated';

const level = (name: (typeof CORE_MASTERY_LEVELS)[number]): number =>
  CORE_MASTERY_LEVELS.indexOf(name);

/**
 * What the signed-in person has learned, and the way to what they look after.
 *
 * Opening something is not mastery: it is counted on its own, and only what a
 * person has shown they remember, understand or can use counts as learned.
 */
@Component({
  selector: 'app-device-stewardship',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, ShefaAnswerComponent],
  template: `
    <elohim-page-header>
      <h1 slot="heading">Your stewardship</h1>
      <p slot="purpose">What you have learned, and what you look after.</p>
      @if (records()) {
        <button
          slot="actions"
          type="button"
          data-testid="refresh-btn"
          [disabled]="loading()"
          (click)="refresh()"
        >
          <elohim-icon name="refresh"></elohim-icon>
          {{ loading() ? 'Refreshing' : 'Refresh' }}
        </button>
      }
    </elohim-page-header>

    @if (answer(); as why) {
      <app-shefa-answer
        data-testid="stewardship-answer"
        subject="your stewardship"
        signedOutWords="What you learn is yours to keep, and it grows into what you can look after for others."
        [answer]="why"
        (retry)="refresh()"
      ></app-shefa-answer>
    } @else {
      <section aria-labelledby="learned">
        <elohim-page-header variant="section">
          <h2 slot="heading" id="learned">Learned</h2>
        </elohim-page-header>
        @if (failure()) {
          <elohim-state-panel compact state="could-not-load" (retry)="refresh()">
            <p slot="heading">We couldn't refresh this. You are looking at the last answer.</p>
          </elohim-state-panel>
        }
        @if (started() === 0) {
          <elohim-state-panel state="empty" data-testid="stewardship-empty">
            <h3 slot="heading">Nothing learned here yet</h3>
            <p>
              When you open something and answer its questions, how well you know it appears here.
            </p>
            <a slot="action" [attr.href]="lamadHref">Find something to learn</a>
          </elohim-state-panel>
        } @else {
          <elohim-card-grid surface role="list" style="--elohim-card-grid-min: 11rem">
            @for (stat of stats(); track stat.label) {
              <div role="listitem" class="stat">
                <span class="stat-value">{{ stat.value }}</span>
                <span>{{ stat.label }}</span>
              </div>
            }
          </elohim-card-grid>
          <p class="more"><a [attr.href]="lamadHref">Go on learning</a></p>
        }
      </section>
    }

    <section class="next" aria-labelledby="looked-after">
      <elohim-page-header variant="section">
        <h2 slot="heading" id="looked-after">Looked after</h2>
      </elohim-page-header>
      <elohim-card-grid surface>
        <a routerLink="/shefa/cluster">
          <h3>Your devices</h3>
          <p>The devices that keep your things, and how much room they have.</p>
        </a>
        <a routerLink="/shefa/resources">
          <h3>Resources</h3>
          <p>Everything in the commons that you can open and read, sorted by kind.</p>
        </a>
        <a routerLink="/identity/profile" fragment="network">
          <h3>Where your account lives</h3>
          <p>Whether your keys are kept on your own device, or at a doorway.</p>
        </a>
      </elohim-card-grid>
    </section>
  `,
  styles: [
    SHEFA_PAGE_STYLES,
    `
      .stat {
        display: flex;
        flex-direction: column;
        gap: var(--el-space-2xs);
      }

      .stat-value {
        color: var(--el-text-strong);
        font-size: 1.75rem;
        font-weight: 600;
        line-height: 1.2;
      }

      .next {
        margin-block-start: var(--el-space-xl);
      }

      .more {
        margin: var(--el-space-md) 0 0;
      }

      .more a {
        color: var(--el-link);
      }

      h3 {
        margin: 0 0 var(--el-space-2xs);
        font-size: 1.125rem;
      }

      elohim-card-grid p {
        margin: 0;
      }
    `,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DeviceStewardshipComponent {
  readonly lamadHref = '/lamad'; // route-literal-ok: sanctioned cross-bundle mount link (elohim-app gospel), not a minted content link

  protected readonly me = inject(SignedInPersonService);
  private readonly mastery = inject(MasteryService);

  readonly records = signal<ContentMasteryView[] | null>(null);
  readonly loading = signal(false);
  readonly failure = signal<unknown>(null);

  protected readonly answer = computed(() => answerFor(this.me, this, this.records()));

  /** How many things were opened at all. */
  readonly started = computed(() => this.atLeast('seen'));

  readonly stats = computed(() => {
    const known = this.atLeast('remember');
    const used = this.atLeast('apply');
    const stats = [
      { label: 'opened', value: this.started() },
      { label: 'remembered or understood', value: known - used },
      { label: 'that you can put to use', value: used },
    ];
    const fading = (this.records() ?? []).filter(
      r => r.needsRefresh && levelOf(r) >= level('remember')
    ).length;
    return fading > 0 ? [...stats, { label: 'worth another look', value: fading }] : stats;
  });

  constructor() {
    readForPerson(
      () => this.read(),
      () => {
        this.records.set(null);
        this.failure.set(null);
      }
    );
  }

  refresh(): void {
    readAgain(() => this.read());
  }

  private async read(): Promise<void> {
    const { humanId } = this.me.require();
    this.loading.set(true);
    this.failure.set(null);
    try {
      const records = await firstValueFrom(this.mastery.getMasteryForHuman(humanId));
      if (this.me.humanId() === humanId) this.records.set(records);
    } catch (error: unknown) {
      this.failure.set(error);
    } finally {
      this.loading.set(false);
    }
  }

  private atLeast(name: (typeof CORE_MASTERY_LEVELS)[number]): number {
    return (this.records() ?? []).filter(r => levelOf(r) >= level(name)).length;
  }
}

function levelOf({ masteryLevel }: ContentMasteryView): number {
  return (CORE_MASTERY_LEVELS as readonly string[]).indexOf(masteryLevel);
}
