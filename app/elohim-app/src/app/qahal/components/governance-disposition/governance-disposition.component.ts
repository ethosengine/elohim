import 'elohim-core/register';

import {
  CUSTOM_ELEMENTS_SCHEMA,
  Component,
  computed,
  effect,
  inject,
  input,
  signal,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { GovernanceApiService } from '@elohim/service';

import { plainWords, proposalKindLabel } from '../../utils/plain-words';
import { SignInStepComponent } from '../sign-in-step/sign-in-step.component';

import type { GovernanceDispositionView, JsonValue } from '@elohim/storage-client/generated';

type Leaning = 'riskTolerance' | 'changeOpenness' | 'consensusPreference';

/** The three things the profile measures, each between two ends. */
const LEANINGS: readonly {
  key: Leaning;
  label: string;
  low: string;
  high: string;
  testid: string;
}[] = [
  {
    key: 'riskTolerance',
    label: 'When the outcome is uncertain',
    low: 'Be careful',
    high: 'Try it',
    testid: 'risk-tolerance-slider',
  },
  {
    key: 'changeOpenness',
    label: 'When someone suggests a change',
    low: 'Keep what works',
    high: 'Welcome it',
    testid: 'change-openness-slider',
  },
  {
    key: 'consensusPreference',
    label: 'When people disagree',
    low: 'Decide and move on',
    high: 'Wait until all agree',
    testid: 'consensus-preference-slider',
  },
];

/**
 * How you tend to decide: a profile the node forms from your votes and challenges, which
 * you can correct.
 *
 * It belongs to a signed-in person. A visitor's session is not one, so a visitor is asked
 * to sign in and nothing is requested. The node answers "not found" both when it has no
 * profile and when it does not serve profiles at all, so the page claims neither.
 */
@Component({
  selector: 'app-governance-disposition',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, SignInStepComponent],
  template: `
    <elohim-page-header>
      <h1 slot="heading">Your governance profile</h1>
      <p slot="purpose">
        How you tend to decide, formed from your votes and challenges, and yours to correct.
      </p>
    </elohim-page-header>

    @if (!targetHumanId()) {
      <app-sign-in-step
        heading="Sign in to see your profile"
        reason="It is about you, so we need to know who you are."
      />
    } @else if (disposition(); as disposition) {
      <div class="profile">
        @for (leaning of leanings; track leaning.key) {
          <div>
            <label [attr.for]="leaning.testid">{{ leaning.label }}</label>
            <input
              type="range"
              min="0"
              max="1"
              step="0.01"
              [id]="leaning.testid"
              [attr.data-testid]="leaning.testid"
              [attr.aria-describedby]="leaning.testid + '-ends'"
              [value]="edited()[leaning.key]"
              [disabled]="!editing()"
              (input)="onLeaningChange(leaning.key, $event)"
            />
            <p class="ends" [id]="leaning.testid + '-ends'">
              <span>{{ leaning.low }}</span>
              <span>{{ leaning.high }}</span>
            </p>
          </div>
        }

        @if (priorities().length > 0) {
          <section>
            <h2>What matters most to you</h2>
            <ul>
              @for (priority of priorities(); track priority) {
                <li>{{ priority }}</li>
              }
            </ul>
          </section>
        }

        <section>
          <h2>What it is formed from</h2>
          <p>
            {{ counted(disposition.totalVotesCast, 'vote') }},
            {{ counted(disposition.totalChallengesFiled, 'challenge') }} and
            {{ counted(disposition.totalSignalsRecorded, 'other response') }}.
          </p>
          @if (votingPattern().length > 0) {
            <ul>
              @for (way of votingPattern(); track way) {
                <li>{{ way }}</li>
              }
            </ul>
          }
        </section>

        <div class="actions">
          @if (editing()) {
            <elohim-button
              variant="primary"
              data-testid="save-disposition-btn"
              [attr.disabled]="saving() ? '' : null"
              (click)="save()"
            >
              {{ saving() ? 'Saving' : 'Save' }}
            </elohim-button>
            <elohim-button
              variant="secondary"
              data-testid="cancel-edit-btn"
              (click)="stopEditing()"
            >
              Cancel
            </elohim-button>
          } @else {
            <elohim-button
              variant="secondary"
              data-testid="adjust-manually-btn"
              (click)="editing.set(true)"
            >
              Correct it
            </elohim-button>
            <elohim-button
              variant="secondary"
              data-testid="recompute-btn"
              [attr.disabled]="recomputing() ? '' : null"
              (click)="recompute()"
            >
              {{ recomputing() ? 'Forming it again' : 'Form it again from what I have done' }}
            </elohim-button>
          }
        </div>
        @if (problem()) {
          <p class="problem" role="alert">{{ problem() }}</p>
        }
      </div>
    } @else {
      <elohim-state-panel [attr.state]="state()" (retry)="load()">
        @switch (state()) {
          @case ('loading') {
            <h2 slot="heading">Looking for your profile</h2>
          }
          @case ('not-built') {
            <h2 slot="heading">We cannot show you a profile yet</h2>
            <p>
              Profiles are not built here yet, so we cannot tell you whether you have one. Once they
              are, yours forms from your votes and challenges.
            </p>
            <a slot="action" routerLink="/community">Go to Community</a>
          }
          @default {
            <h2 slot="heading">We couldn't load your profile</h2>
          }
        }
      </elohim-state-panel>
    }
  `,
  styles: `
    .profile {
      display: grid;
      gap: var(--el-space-md);
      max-inline-size: 40rem;
    }

    label {
      color: var(--el-text-strong);
      font-weight: 600;
    }

    input {
      inline-size: 100%;
      min-block-size: 1.5rem;
      margin: 0;
      accent-color: var(--el-action);
    }

    .ends {
      display: flex;
      justify-content: space-between;
      gap: var(--el-space-sm);
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }

    h2,
    p,
    ul {
      margin: 0;
    }

    .profile h2 {
      font-size: 1.125rem;
    }

    ul {
      padding-inline-start: var(--el-space-md);
    }

    .actions {
      display: flex;
      flex-wrap: wrap;
      gap: var(--el-space-xs);
    }

    .problem {
      color: var(--el-error);
    }
  `,
})
export class GovernanceDispositionComponent {
  /** Whose profile, when a host says so. The route binds nothing, so it stays optional. */
  readonly humanId = input<string | undefined>(undefined);

  private readonly governanceApi = inject(GovernanceApiService);
  private readonly me = inject(SignedInPersonService);

  protected readonly targetHumanId = computed(() => this.humanId() ?? this.me.humanId());

  readonly leanings = LEANINGS;
  readonly disposition = signal<GovernanceDispositionView | null>(null);
  readonly state = signal<'loading' | 'not-built' | 'could-not-load'>('loading');
  readonly loading = computed(() => this.state() === 'loading' && !!this.targetHumanId());
  readonly editing = signal(false);
  readonly saving = signal(false);
  readonly recomputing = signal(false);
  readonly problem = signal('');

  /** What the sliders show. Separate from the kept profile, so cancelling loses only the edits. */
  readonly edited = signal<Record<Leaning, number>>({
    riskTolerance: 0,
    changeOpenness: 0,
    consensusPreference: 0,
  });

  readonly priorities = computed(() => {
    const values = this.disposition()?.priorityValues;
    return Array.isArray(values)
      ? values.filter((value): value is string => typeof value === 'string').map(plainWords)
      : [];
  });

  /** The ways this person has voted, most used first. */
  readonly votingPattern = computed(() => {
    const summary = this.disposition()?.votingPatternSummary;
    if (!summary || typeof summary !== 'object' || Array.isArray(summary)) return [];
    return Object.entries(summary as Record<string, JsonValue>)
      .filter((entry): entry is [string, number] => typeof entry[1] === 'number' && entry[1] > 0)
      .sort(([, a], [, b]) => b - a)
      .map(([way, percent]) => `${proposalKindLabel(way)}: ${percent}% of your votes`);
  });

  constructor() {
    effect(() => {
      if (this.targetHumanId()) void this.load();
    });
  }

  counted(count: number, what: string): string {
    return count === 1 ? `1 ${what}` : `${count} ${what}s`;
  }

  async load(): Promise<void> {
    const humanId = this.targetHumanId();
    if (!humanId) return;

    this.keep(null);
    this.editing.set(false);
    this.problem.set('');
    this.state.set('loading');
    try {
      const disposition = await this.governanceApi.getDisposition(humanId);
      if (this.targetHumanId() !== humanId) return;
      this.keep(disposition);
      this.state.set('not-built');
    } catch {
      if (this.targetHumanId() === humanId) this.state.set('could-not-load');
    }
  }

  stopEditing(): void {
    this.keep(this.disposition());
    this.editing.set(false);
  }

  onLeaningChange(leaning: Leaning, event: Event): void {
    const value = Number((event.target as HTMLInputElement).value);
    this.edited.update(edited => ({ ...edited, [leaning]: value }));
  }

  async save(): Promise<void> {
    const humanId = this.targetHumanId();
    if (!humanId || this.saving()) return;

    this.saving.set(true);
    this.problem.set('');
    try {
      this.keep(
        await this.governanceApi.updateDisposition(humanId, {
          ...this.edited(),
          priorityValues: null,
        })
      );
      this.editing.set(false);
    } catch {
      this.problem.set('Your changes were not saved. They are still here, so you can try again.');
    } finally {
      this.saving.set(false);
    }
  }

  async recompute(): Promise<void> {
    const humanId = this.targetHumanId();
    if (!humanId || this.recomputing()) return;

    this.recomputing.set(true);
    this.problem.set('');
    try {
      this.keep(await this.governanceApi.computeDisposition(humanId));
    } catch {
      this.problem.set('Your profile could not be formed again. This is the one from before.');
    } finally {
      this.recomputing.set(false);
    }
  }

  private keep(disposition: GovernanceDispositionView | null): void {
    this.disposition.set(disposition);
    if (!disposition) return;
    const { riskTolerance, changeOpenness, consensusPreference } = disposition;
    this.edited.set({ riskTolerance, changeOpenness, consensusPreference });
  }
}
