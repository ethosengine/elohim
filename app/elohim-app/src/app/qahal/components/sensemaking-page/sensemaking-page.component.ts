import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component, computed, effect, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { GovernanceApiService } from '@elohim/service';

import { BracketSynthesisService } from '../../services/bracket-synthesis.service';
import { GovernedItemService, type GovernedItem } from '../../services/governed-item.service';
import { nameTab } from '../../utils/name-tab';
import { kindWords } from '../../utils/plain-words';
import { ContributeStatementComponent } from '../contribute-statement/contribute-statement.component';
import { OpinionClusterComponent } from '../opinion-cluster/opinion-cluster.component';

import type { SensemakingResultView } from '@elohim/storage-client/generated';

/**
 * Where people agree about one thing (`?entityType=content&entityId=…`): answer what
 * others have said, see who answered alike, and find what they share.
 */
@Component({
  selector: 'app-sensemaking-page',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, ContributeStatementComponent, OpinionClusterComponent],
  template: `
    <elohim-page-header>
      @if (item()?.link; as link) {
        <a slot="back" [routerLink]="link">{{ item()?.title ?? 'Back to it' }}</a>
      }
      <h1 slot="heading">Where people agree</h1>
      <p slot="purpose">
        @if (item()?.title; as title) {
          What people think about “{{ title }}”. The aim is to understand each other, not to win.
        } @else {
          Answer what others have said, and see what you share. The aim is to understand each other,
          not to win.
        }
      </p>
    </elohim-page-header>

    @if (!about()) {
      <elohim-state-panel state="empty">
        <h2 slot="heading">Start from one group</h2>
        <p>
          People talk about one thing at a time here. Open a household or group, and its page leads
          here.
        </p>
        <a slot="action" routerLink="/community/directory" [queryParams]="{ view: 'groups' }">
          Choose a group
        </a>
      </elohim-state-panel>
    } @else {
      <section>
        <elohim-page-header variant="section">
          <h2 slot="heading">What people have said</h2>
          <p slot="purpose" data-testid="who-can-tell">
            No names are shown, but anyone can read this page, and it sends every reader the account
            id of whoever wrote or answered.
          </p>
        </elohim-page-header>
        <app-contribute-statement
          [entityType]="about()!.entityType"
          [entityId]="about()!.entityId"
          (contributed)="loadResult()"
        />
      </section>

      <section>
        <elohim-page-header variant="section">
          <h2 slot="heading">How the answers sit together</h2>
        </elohim-page-header>
        @if (mapState(); as state) {
          <elohim-state-panel compact [attr.state]="state" (retry)="loadResult()">
            @switch (state) {
              @case ('loading') {
                <h3 slot="heading">Gathering the answers</h3>
              }
              @case ('empty') {
                <h3 slot="heading">Nobody has answered yet</h3>
                <p>Once a few people have, you see here who answered alike and what they share.</p>
              }
              @default {
                <h3 slot="heading">We couldn't load the answers</h3>
              }
            }
          </elohim-state-panel>
        } @else {
          <app-opinion-cluster [result]="result()!" />
        }
      </section>

      @if (!mapState()) {
        <section>
          <elohim-page-header variant="section">
            <h2 slot="heading">What people share</h2>
          </elohim-page-header>
          <ul>
            @for (statement of result()!.bridgingStatements; track statement.id) {
              <li>{{ statement.text }}</li>
            } @empty {
              <li class="none">Nothing yet that people in different groups agree on.</li>
            }
          </ul>
          @if (result()!.bridgingStatements.length > 0 && me.isSignedIn()) {
            <elohim-button
              variant="secondary"
              data-testid="synthesize-bracket"
              [attr.disabled]="synthesizing() ? '' : null"
              (click)="synthesizeBracket()"
            >
              {{ synthesizing() ? 'Keeping them' : 'Keep these as a proposal' }}
            </elohim-button>
          }
          <p role="status">{{ message() }}</p>
        </section>

        @if (result()!.divisiveStatements.length > 0) {
          <section>
            <elohim-page-header variant="section">
              <h2 slot="heading">What needs more talking over</h2>
            </elohim-page-header>
            <ul>
              @for (statement of result()!.divisiveStatements; track statement.id) {
                <li>{{ statement.text }}</li>
              }
            </ul>
          </section>
        }
      }
    }
  `,
  styles: `
    section {
      padding-block-end: var(--el-space-xl);
    }

    ul {
      display: grid;
      gap: var(--el-space-xs);
      max-inline-size: 65ch;
      margin: 0;
      padding: 0 0 var(--el-space-sm) var(--el-space-md);
      color: var(--el-text-strong);
    }

    .none {
      color: var(--el-text);
      list-style: none;
      margin-inline-start: calc(-1 * var(--el-space-md));
    }

    p {
      margin: 0;
    }
  `,
})
export class SensemakingPageComponent {
  private readonly governanceApi = inject(GovernanceApiService);
  private readonly bracketSynthesis = inject(BracketSynthesisService);
  private readonly items = inject(GovernedItemService);
  protected readonly me = inject(SignedInPersonService);
  private readonly query = toSignal(inject(ActivatedRoute).queryParamMap);

  /** The thing the address names, or null when it names none. */
  readonly about = computed(() => {
    const entityType = this.query()?.get('entityType');
    const entityId = this.query()?.get('entityId');
    return entityType && entityId ? { entityType, entityId } : null;
  });

  readonly item = signal<GovernedItem | null>(null);
  readonly result = signal<SensemakingResultView | null>(null);
  private readonly failed = signal(false);
  readonly synthesizing = signal(false);
  readonly message = signal('');

  /** Why there is no map to draw, or null when there is one. */
  readonly mapState = computed<'loading' | 'empty' | 'could-not-load' | null>(() => {
    const result = this.result();
    if (result) return result.participantPositions.length === 0 ? 'empty' : null;
    return this.failed() ? 'could-not-load' : 'loading';
  });

  constructor() {
    nameTab(() => {
      const title = this.item()?.title;
      return title ? `Where people agree about ${title}` : null;
    });
    effect(() => {
      const about = this.about();
      this.item.set(null);
      this.result.set(null);
      this.message.set('');
      if (!about) return;
      void this.loadResult();
      void this.items.describe(about.entityType, about.entityId).then(item => {
        if (this.about() === about) this.item.set(item);
      });
    });
  }

  /** The map stays up while newer answers come in, so it does not flicker with each vote. */
  async loadResult(): Promise<void> {
    const about = this.about();
    if (!about) return;
    this.failed.set(false);
    try {
      const result = await this.governanceApi.getClusters(about.entityType, about.entityId);
      if (this.about() === about) this.result.set(result);
    } catch {
      if (this.about() === about) this.failed.set(true);
    }
  }

  /**
   * Keep what they share as a proposal. The person who asks is the proposer.
   * It stays open and unvoted: no page takes a vote yet, so none is promised.
   */
  async synthesizeBracket(): Promise<void> {
    const result = this.result();
    const about = this.about();
    const proposerId = this.me.humanId();
    if (!result || !about || !proposerId || this.synthesizing()) return;

    this.synthesizing.set(true);
    this.message.set('');
    try {
      await this.bracketSynthesis.synthesizeBracket(about.entityId, result, {
        proposerId,
        about: this.item()?.title ?? kindWords(about.entityType),
      });
      this.message.set(
        'They are kept as a proposal, under your account. Nobody can vote on it yet.'
      );
    } catch {
      this.message.set('That was not saved. Please try again.');
    } finally {
      this.synthesizing.set(false);
    }
  }
}
