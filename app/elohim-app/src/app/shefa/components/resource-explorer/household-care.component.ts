import 'elohim-core/register';

import { Component, computed, CUSTOM_ELEMENTS_SCHEMA, inject, resource } from '@angular/core';
import { RouterLink } from '@angular/router';

import { catchError, map } from 'rxjs/operators';

import { firstValueFrom, forkJoin, of } from 'rxjs';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { HouseholdResilienceService } from '@app/lamad/services/household-resilience.service';
import { ResourceExplorerService } from '@app/shefa/services/resource-explorer.service';

import { eprToUniversalHref } from '@elohim/service';

import { ShefaAnswerComponent } from '../shared/shefa-answer.component';

import type { HouseholdResilienceView } from '@app/generated/household-resilience-view';

const PROTECTION_WORDS: Record<HouseholdResilienceView['protectionStatus'], string> = {
  protected: 'Well protected',
  partial: 'Partly protected',
  'at-risk': 'At risk of being lost',
};

interface CaredFor {
  contentId: string;
  title: string;
  href: string;
  share: string;
  protection: string;
}

/** What the reader's household has agreed to look after, and how safe each thing is. */
@Component({
  selector: 'app-household-care',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, ShefaAnswerComponent],
  template: `
    @if (!person()) {
      <app-shefa-answer
        answer="not-signed-in"
        subject="what your household looks after"
        signedOutWords="It is shown to the people in the household."
      />
    } @else if (panel(); as state) {
      <elohim-state-panel [attr.state]="state" (retry)="held.reload()">
        @switch (state) {
          @case ('loading') {
            <h2 slot="heading">Looking for what your household looks after</h2>
          }
          @case ('could-not-load') {
            <h2 slot="heading">We couldn't load what your household looks after</h2>
            <p>We could not reach it just now. Try again in a moment.</p>
          }
          @case ('empty') {
            @if (held.value()?.inHousehold) {
              <h2 slot="heading" data-testid="stewarded-empty">
                Your household looks after nothing here yet
              </h2>
              <p>When it agrees to keep something from the commons, you will find it here.</p>
            } @else {
              <h2 slot="heading" data-testid="stewarded-empty">You are not in a household here</h2>
              <p>Things from the commons are kept by households, together.</p>
            }
          }
        }
      </elohim-state-panel>
    } @else {
      <elohim-card-grid surface data-testid="stewarded-content-list">
        @for (item of held.value()?.items ?? []; track item.contentId) {
          <a [routerLink]="item.href" [attr.data-testid]="'stewarded-' + item.contentId">
            <h2>{{ item.title }}</h2>
            <p>{{ item.share }}</p>
            <p [attr.data-testid]="'resilience-' + item.contentId">{{ item.protection }}</p>
          </a>
        }
      </elohim-card-grid>
    }
  `,
  styles: `
    :host {
      display: block;
    }

    elohim-card-grid h2 {
      font-size: 1.125rem;
      overflow-wrap: anywhere;
    }
  `,
})
export class HouseholdCareComponent {
  private readonly explorer = inject(ResourceExplorerService);
  private readonly resilience = inject(HouseholdResilienceService);
  private readonly me = inject(SignedInPersonService);

  readonly person = this.me.person;

  readonly held = resource({
    params: () => this.me.humanId() ?? undefined,
    loader: async ({ params }) => this.read(params),
  });

  readonly panel = computed(() => {
    if (this.held.error()) return 'could-not-load';
    if (!this.held.hasValue()) return 'loading';
    return this.held.value().items.length === 0 ? 'empty' : null;
  });

  private async read(humanId: string): Promise<{ inHousehold: boolean; items: CaredFor[] }> {
    const care = await firstValueFrom(this.explorer.getHouseholdCare(humanId));
    if (!care || care.items.length === 0) return { inHousehold: care !== null, items: [] };

    const protections = await firstValueFrom(
      forkJoin(
        care.items.map(item =>
          this.resilience.get(item.contentId, care.householdId).pipe(
            map(protectionWords),
            catchError(() => of('How well it is protected is not known just now'))
          )
        )
      )
    );
    return {
      inHousehold: true,
      items: care.items.map((item, index) => ({
        contentId: item.contentId,
        title: item.title ?? 'Something whose title has not arrived',
        href: eprToUniversalHref({ id: item.contentId, tier: 'head' }),
        share: `Your household’s share is ${Math.round(item.share * 100)}%`,
        protection: protections[index],
      })),
    };
  }
}

function protectionWords(view: HouseholdResilienceView): string {
  const count = view.householdsStewarding;
  const households = count === 1 ? '1 household' : `${count} households`;
  return `${PROTECTION_WORDS[view.protectionStatus]}, kept by ${households}`;
}
