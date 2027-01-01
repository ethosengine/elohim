import { formatDate } from '@angular/common';
import { LOCALE_ID, Pipe, PipeTransform, inject } from '@angular/core';

import { parseWireDate } from '../../core/read/wire-date';

/**
 * A date the doorway sent, or "Not recorded" when it sent none or one that cannot be read.
 * That is all an absent date means: it does not say that the thing never happened. Unlike
 * Angular's own date pipe it never throws, so one bad date cannot stop a table.
 *
 *   {{ user.createdAt | recorded: 'medium' }}
 */
@Pipe({ name: 'recorded' })
export class RecordedPipe implements PipeTransform {
  private readonly locale = inject(LOCALE_ID);

  transform(value: unknown, format = 'mediumDate'): string {
    const date = parseWireDate(value);
    return date ? formatDate(date, format, this.locale) : 'Not recorded';
  }
}
