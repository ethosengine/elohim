import { Component, inject, signal } from '@angular/core';

import { ConfirmDialogService } from '../../../core/notifications/confirm-dialog.service';
import { NotificationService } from '../../../core/notifications/notification.service';
import { Read, anyAnswered, type ReadOptions } from '../../../core/read/read';
import type {
  GraduationCompletedResponse,
  GraduationPendingResponse,
  GraduationPendingUser,
} from '../../../models/doorway.model';
import { DoorwayAdminService } from '../../../services/doorway-admin.service';
import { AddressComponent } from '../../shared/address.component';
import { FigureComponent } from '../../shared/figure.component';
import { ReadNoticeComponent } from '../../shared/read-notice.component';
import { RecordedPipe } from '../../shared/recorded.pipe';
import type { DashboardTab } from './dashboard-tab';
import { WriteAccess, WriteAccessNoticeComponent } from './write-access';

/** People moving to their own node: those who have taken their key, and those who have moved. */
@Component({
  selector: 'app-graduation-tab',
  imports: [
    AddressComponent,
    FigureComponent,
    ReadNoticeComponent,
    RecordedPipe,
    WriteAccessNoticeComponent,
  ],
  providers: [WriteAccess],
  template: `
    <h2>Moving to their own node</h2>
    <app-write-access-notice />
    <section>
      <h3 #ready tabindex="-1">Ready to move</h3>
      <p class="lead">
        People who have taken their key and are not yet recorded as running their own node.
      </p>
      <app-read-notice
        [read]="pending"
        what="the people who are ready to move"
        [empty]="pending.value()?.users?.length === 0"
        emptyText="Nobody is ready to move right now."
      />
      @if (pending.value()?.users; as users) {
        @if (users.length > 0) {
          <table>
            <caption class="sr-only">People who are ready to move</caption>
            <thead>
              <tr>
                <th scope="col">Name</th>
                <th scope="col">Took their key</th>
                @if (access.offered()) {
                  <th scope="col"><span class="sr-only">Change</span></th>
                }
              </tr>
            </thead>
            <tbody>
              @for (user of users; track user.agentPubKey) {
                <tr>
                  <th scope="row"><app-address [address]="user.identifier" /></th>
                  <td data-label="Took their key">{{ user.keyExportedAt | recorded }}</td>
                  @if (access.offered()) {
                    <td class="act">
                      <button
                        type="button"
                        [attr.aria-label]="'Record ' + user.identifier + ' as graduated'"
                        (click)="recordAsGraduated(user, ready)"
                        [attr.aria-disabled]="recording() === user.agentPubKey || null"
                      >
                        {{
                          recording() === user.agentPubKey ? 'Recording…' : 'Record as graduated'
                        }}
                      </button>
                    </td>
                  }
                </tr>
              }
            </tbody>
          </table>
        }
      }
    </section>

    <section>
      <h3>Moved</h3>
      <p class="lead">People recorded as running their own node.</p>
      <app-read-notice
        [read]="completed"
        what="the people who have moved"
        [empty]="completed.value()?.users?.length === 0"
        emptyText="Nobody has moved to their own node yet."
      />
      @if (completed.value(); as done) {
        @if (done.users.length > 0) {
          <div class="figures">
            <app-figure label="Places given back" [value]="done.freedCapacity" />
            <app-figure label="Places still held here" [value]="done.orphanedCount" />
          </div>
          <table>
            <caption class="sr-only">People who have moved</caption>
            <thead>
              <tr>
                <th scope="col">Name</th>
                <th scope="col">Graduated</th>
                <th scope="col">Their place here</th>
              </tr>
            </thead>
            <tbody>
              @for (user of done.users; track user.agentPubKey) {
                <tr>
                  <th scope="row"><app-address [address]="user.identifier" /></th>
                  <td data-label="Graduated">{{ user.stewardshipAt | recorded }}</td>
                  <td data-label="Their place here">
                    {{ user.needsCleanup ? 'Still holds a place on this doorway' : 'Given back' }}
                  </td>
                </tr>
              }
            </tbody>
          </table>
        }
      }
    </section>
  `,
  styleUrl: './tab-blocks.css',
  styles: `
    h2 {
      margin-bottom: var(--el-space-sm);
    }
  `,
})
export class GraduationTabComponent implements DashboardTab {
  private readonly admin = inject(DoorwayAdminService);
  private readonly notify = inject(NotificationService);
  private readonly confirmDialog = inject(ConfirmDialogService);
  protected readonly access = inject(WriteAccess);

  readonly pending = new Read<GraduationPendingResponse>(() => this.admin.getGraduationPending());
  readonly completed = new Read<GraduationCompletedResponse>(() =>
    this.admin.getGraduationCompleted()
  );
  /** The agent key of the person being recorded. */
  readonly recording = signal<string | null>(null);

  refresh(options?: ReadOptions): Promise<boolean> {
    return anyAnswered([this.access.load(options), this.reread(options)]);
  }

  /** `heading` takes the focus when the row that had it is gone. */
  async recordAsGraduated(user: GraduationPendingUser, heading: HTMLElement): Promise<void> {
    if (this.recording()) return;
    const name = user.identifier;
    const yes = await this.confirmDialog.confirm({
      title: `Record ${name} as graduated?`,
      text: `This records that ${name} runs their own node and removes the place this doorway holds for them.`,
      action: 'Record as graduated',
      danger: true,
    });
    if (!yes) return;

    this.recording.set(user.agentPubKey);
    const result = await this.admin.recordAsGraduated(user.agentPubKey);
    this.access.heed(result);
    this.recording.set(null);
    if (result.kind === 'done' && result.recorded !== name) {
      this.notify.warning(
        result.recorded
          ? `The doorway says it recorded ${result.recorded} as running their own node, not ${name}.`
          : `The doorway did not say whom it recorded, so it may not be ${name}. Look for them under Moved.`
      );
    } else {
      const done = `${name} is recorded as running their own node.`;
      this.notify.outcome(result, `record ${name} as graduated`, done);
    }
    if (result.kind === 'done') {
      await this.reread();
      heading.focus();
    }
  }

  private reread(options?: ReadOptions): Promise<boolean> {
    return anyAnswered([this.pending.load(options), this.completed.load(options)]);
  }
}
