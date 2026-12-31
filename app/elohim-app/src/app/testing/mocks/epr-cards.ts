import { of } from 'rxjs';

import { EPR_RESOLUTION_PROVIDER } from '@app/elohim/providers/epr-resolution.provider';
import { ResilienceService } from '@app/lamad/services/resilience.service';

import type { Provider } from '@angular/core';

/**
 * For a page that shows EPR cards but is not a test of them: every card finds
 * nothing, and asks nothing of the network.
 */
export const provideQuietEprCards = (): Provider[] => [
  {
    provide: EPR_RESOLUTION_PROVIDER,
    useValue: {
      resolveHead: async () => Promise.resolve({ state: 'missing' }),
      resolveRoute: () => null,
      resolveBody: async () => Promise.resolve({ state: 'missing' }),
    },
  },
  { provide: ResilienceService, useValue: { getContentResilience: () => of(null) } },
];
