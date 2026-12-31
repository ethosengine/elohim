import { DatePipe, SlicePipe } from '@angular/common';
import { Component, inject } from '@angular/core';

import { AccountService } from '../../../services/account.service';

@Component({
  selector: 'app-key-list',
  standalone: true,
  imports: [DatePipe, SlicePipe],
  templateUrl: './key-list.component.html',
  styles: `
    :host,
    .key {
      display: grid;
      gap: var(--el-space-2xs);
    }

    :host {
      gap: var(--el-space-sm);
    }
  `,
})
export class KeyListComponent {
  readonly account = inject(AccountService);
}
