import { DatePipe } from '@angular/common';
import { Component, inject, signal } from '@angular/core';

import { AccountService } from '../../../services/account.service';
import { RevocationService } from '../../../services/revocation.service';

const NOTHING_SENT = 'We could not send your answer, so nothing was changed. Try again later.';

@Component({
  selector: 'app-vote-as-ec',
  standalone: true,
  imports: [DatePipe],
  templateUrl: './vote-as-ec.component.html',
  styleUrl: '../../../../imagodei/components/identity-page.css',
})
export class VoteAsEcComponent {
  readonly account = inject(AccountService);
  private readonly rev = inject(RevocationService);

  /** Local error surfaced per-vote action; clears on next action. */
  readonly errorMsg = signal<string | null>(null);

  async vote(id: string, decision: 'approve' | 'reject'): Promise<void> {
    this.errorMsg.set(null);
    const ok = await this.rev.voteOnRecovery(id, decision);
    if (ok) {
      await this.account.refresh();
    } else {
      this.errorMsg.set(this.rev.error() ?? NOTHING_SENT);
    }
  }
}
