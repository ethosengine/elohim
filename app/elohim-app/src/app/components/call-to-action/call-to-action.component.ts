import { Component, CUSTOM_ELEMENTS_SCHEMA, computed, inject } from '@angular/core';
import { RouterLink } from '@angular/router';

import 'elohim-core/register';

import { EprRelationshipCardComponent } from '@app/elohim/components/epr-relationship-card/epr-relationship-card.component';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { IdentityService } from '@app/imagodei/services/identity.service';

import type { EprRelationship } from '@app/elohim/models/epr-head.model';

// @coverage: 100.0% (2026-02-24)

/** One step of the stewardship ladder, as it stands for the person reading. */
interface Rung {
  name: string;
  about: string;
  /** Where they are, or why this one cannot be taken today. */
  standing?: string;
  here?: boolean;
}

const HERE = 'You are here';

@Component({
  selector: 'app-call-to-action',
  imports: [EprRelationshipCardComponent, RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './call-to-action.component.html',
  styleUrl: './call-to-action.component.css',
})
export class CallToActionComponent {
  private readonly identity = inject(IdentityService);

  readonly signedIn = inject(SignedInPersonService).isSignedIn;
  readonly manifesto: EprRelationship = { type: 'START', target: 'manifesto' };

  readonly rungs = computed<Rung[]>(() => {
    const signedIn = this.signedIn();
    const ownKeys = signedIn && this.identity.mode() === 'steward';
    const at = (here: boolean, otherwise?: string): Pick<Rung, 'here' | 'standing'> =>
      here ? { here, standing: HERE } : { standing: otherwise };

    return [
      {
        name: 'Visitor',
        about: 'Reading without an account. Only this browser remembers you.',
        ...at(!signedIn),
      },
      {
        name: 'Hosted',
        about: 'An account on elohim.host. The doorway keeps your keys for you.',
        ...at(signedIn && !ownKeys),
      },
      {
        name: 'App Steward',
        about: 'The desktop app on your own computer, with your keys in your own hands.',
        ...at(ownKeys, 'Not offered for download here yet.'),
      },
      {
        name: 'Node Steward',
        about: 'A small always-on machine for your household and the people you carry.',
        standing: 'Set up by hand today, from the code.',
      },
    ];
  });
}
