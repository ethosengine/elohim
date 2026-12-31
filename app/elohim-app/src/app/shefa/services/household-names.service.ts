import { Injectable, inject, signal } from '@angular/core';

import { CollectiveService } from '@app/qahal/services/collective.service';

/**
 * The names households go by, for the views that send only their ids.
 *
 * Reads the list of collectives once, and only when a page has a household
 * without a name. When it cannot be read, a household is still "A household".
 */
@Injectable({ providedIn: 'root' })
export class HouseholdNamesService {
  private readonly collectives = inject(CollectiveService);
  private readonly names = signal<ReadonlyMap<string, string>>(new Map());
  private asked = false;

  /** The household's name, or plain words when no record holds one. Never its id. */
  nameOf(householdId: string, given?: string | null): string {
    const names = [given?.trim(), this.names().get(householdId)];
    return names.find(Boolean) ?? 'A household';
  }

  /** Look the names up when any of these households came without one. */
  lookUpFor(households: readonly { householdId?: string; displayName?: string | null }[]): void {
    if (this.asked || households.every(h => h.displayName?.trim())) return;
    this.asked = true;
    this.collectives.listCollectives().subscribe({
      next: list => this.names.set(new Map(list.map(c => [c.id, c.name]))),
      error: () => (this.asked = false),
    });
  }
}
