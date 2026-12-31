import { InjectionToken, inject } from '@angular/core';

import { ContentMasteryService } from '@app/lamad/services/content-mastery.service';

/** What signing in needs from the learning pillar: send on what a visitor has mastered. */
export interface IVisitorMastery {
  migrateToBackend(): Promise<{ success: boolean; migrated: number }>;
}

/** The one place imagodei names the learning bundle's mastery service. */
export const VISITOR_MASTERY = new InjectionToken<IVisitorMastery>('VisitorMastery', {
  providedIn: 'root',
  factory: () => inject(ContentMasteryService),
});
