import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';

import { firstValueFrom } from 'rxjs';

/** The thing a challenge, a statement or a vote is about. */
export interface GovernedItem {
  /** Its own title, or null when that has not arrived. */
  title: string | null;
  /** Router commands to its page, or null when it has none. */
  link: string[] | null;
}

/** Finds the title of the thing people are talking about, and the way back to it. */
@Injectable({ providedIn: 'root' })
export class GovernedItemService {
  private readonly http = inject(HttpClient);

  /** Never fails: a title that did not arrive is null, and the page says so in words. */
  async describe(entityType: string, entityId: string): Promise<GovernedItem> {
    const id = encodeURIComponent(entityId);
    if (entityType === 'collective') {
      return {
        title: await this.read(`/api/v1/collectives/${id}`, 'name'),
        link: ['/community', 'collective', entityId],
      };
    }
    if (entityType === 'content' || entityType === 'path') {
      return { title: await this.read(`/db/content/${id}`, 'title'), link: ['/epr', entityId] };
    }
    return { title: null, link: null };
  }

  private async read(address: string, field: 'name' | 'title'): Promise<string | null> {
    try {
      const record = await firstValueFrom(
        this.http.get<Partial<Record<'name' | 'title', string>>>(address)
      );
      const words = record[field]?.trim() ?? '';
      return words === '' ? null : words;
    } catch {
      return null;
    }
  }
}
