import { Component, inject, signal } from '@angular/core';

import { AccountService } from '../../../services/account.service';
import { RevocationService } from '../../../services/revocation.service';

const NOTHING_CHANGED = 'We could not revoke your key, so nothing was changed. Try again later.';

@Component({
  selector: 'app-self-revoke',
  standalone: true,
  templateUrl: './self-revoke.component.html',
  styleUrl: '../../../../imagodei/components/identity-page.css',
})
export class SelfRevokeComponent {
  readonly account = inject(AccountService);
  private readonly rev = inject(RevocationService);

  readonly confirming = signal(false);
  readonly working = signal(false);

  /** Why the last try changed nothing, in words for the person. */
  readonly errorMsg = signal<string | null>(null);

  async confirm(): Promise<void> {
    const pubKey = this.account.account()?.activeKeyRotation?.newAgentPubkey;
    if (!pubKey) return;

    this.working.set(true);
    this.errorMsg.set(null);

    const ok = await this.rev.selfRevoke(pubKey);
    if (ok) {
      await this.account.refresh();
      this.confirming.set(false);
    } else {
      // Service sets rev.error; mirror it here so the template can render it
      // without depending on a shared service signal that could be overwritten.
      this.errorMsg.set(this.rev.error() ?? NOTHING_CHANGED);
    }

    this.working.set(false);
  }
}
