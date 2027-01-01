import {
  ChangeDetectionStrategy,
  Component,
  Injectable,
  computed,
  inject,
  signal,
} from '@angular/core';

import { Read, type ReadOptions } from '../../../core/read/read';
import type { WriteResult } from '../../../core/read/write';
import type { UsersResponse } from '../../../models/doorway.model';
import { DoorwayAdminService } from '../../../services/doorway-admin.service';
import { RefusedSignIn } from '../../shared/refused-sign-in';

/**
 * Whether a tab may offer its changes, learnt only from the doorway's own answers. Each tab
 * that changes something provides its own.
 *
 * So that a person is not invited to type an address and then refused, a tab asks first for one
 * row of the account list, which the doorway keeps for administrators as it does these changes.
 */
@Injectable()
export class WriteAccess {
  private readonly admin = inject(DoorwayAdminService);
  private readonly asked = new Read<UsersResponse>(() => this.admin.listUsers({ limit: 1 }));
  private readonly refusedChange = signal<401 | 403 | null>(null);

  /** The status of the newest refusal, or null while nothing has been refused. */
  readonly refusal = computed(() => {
    const state = this.asked.state();
    return this.refusedChange() ?? (state.kind === 'refused' ? state.status : null);
  });

  private readonly unauthorized = new RefusedSignIn(
    () => this.refusal() === 401,
    async () => {
      if (await this.asked.load({ asked: true })) this.forgetRefusedChange();
    }
  );
  /** Why nothing is offered, or null while nothing has been refused. */
  readonly refusedBecause = computed(() => {
    const status = this.refusal();
    if (status === null) return null;
    return status === 401 ? this.unauthorized.why() : 'not-allowed';
  });

  /** The doorway has answered and did not refuse. A failed answer is not a refusal. */
  readonly offered = computed(
    () => this.refusal() === null && this.asked.state().kind !== 'loading'
  );

  load(options: ReadOptions = {}): Promise<boolean> {
    if (options.asked) this.forgetRefusedChange();
    return this.asked.load(options);
  }

  /** Remember a refused change. Returns `result`, to stand inside an expression. */
  heed(result: WriteResult): WriteResult {
    if (result.kind === 'refused') this.refusedChange.set(result.status);
    return result;
  }

  /** A person asked again, perhaps with another sign-in. */
  forgetRefusedChange(): void {
    this.refusedChange.set(null);
  }
}

/** Says, where a tab's changes would be, why they are not offered. */
@Component({
  selector: 'app-write-access-notice',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { role: 'status' },
  template: `
    @switch (access.refusedBecause()) {
      @case ('not-allowed') {
        <p>You can look at this but not change it. Only this doorway's administrators can.</p>
      }
      @case ('ended') {
        <p>Your sign-in has ended. Sign in again to change anything here.</p>
      }
      @case ('unchecked') {
        <p>We couldn't check your sign-in just now, so nothing can be changed here yet.</p>
      }
      @case ('asking') {
        <p>Looking whether you can change anything here…</p>
      }
    }
  `,
  styles: `
    p {
      margin: 0 0 var(--el-space-sm);
      padding: var(--el-space-xs) var(--el-space-sm);
      border-left: 4px solid var(--el-info-line);
      background: var(--el-info-soft);
      color: var(--el-text-strong);
      line-height: 1.5;
    }
  `,
})
export class WriteAccessNoticeComponent {
  protected readonly access = inject(WriteAccess);
}
