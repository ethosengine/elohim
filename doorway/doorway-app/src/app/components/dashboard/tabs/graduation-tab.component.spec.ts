import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';

import { ConfirmDialogService } from '../../../core/notifications/confirm-dialog.service';
import { NotificationService } from '../../../core/notifications/notification.service';
import { GraduationTabComponent } from './graduation-tab.component';

const flushAsync = () => new Promise<void>(resolve => setTimeout(resolve, 0));

/** `GraduationPendingUser`. */
const ana = {
  identifier: 'ana',
  humanId: 'h1',
  agentPubKey: 'uhCAkAna',
  conductorId: null,
  keyExportedAt: null,
};

describe('GraduationTabComponent', () => {
  /** Record ana, let the doorway answer `answer`, and give back what the page says of it. */
  async function record(answer: object) {
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ConfirmDialogService, useValue: { confirm: async () => true } },
      ],
    });
    const http = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(GraduationTabComponent);
    fixture.detectChanges();
    const answerLists = () => {
      http.expectOne('/admin/graduation/pending').flush({ users: [ana], total: 1 });
      http
        .expectOne('/admin/graduation/completed')
        .flush({ users: [], total: 0, freedCapacity: 0, orphanedCount: 0 });
    };
    void fixture.componentInstance.refresh();
    http.expectOne(request => request.url.startsWith('/admin/users')).flush({ users: [] });
    answerLists();
    await flushAsync();
    fixture.detectChanges();

    (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>('td button')!.click();
    await flushAsync();
    http.expectOne('/admin/graduation/force/uhCAkAna').flush(answer);
    await flushAsync();
    answerLists();
    http.verify();
    return TestBed.inject(NotificationService).notifications();
  }

  it('says that a person is recorded when the doorway names them', async () => {
    const said = await record({ status: 'graduated', identifier: 'ana' });
    expect(said).toMatchObject([
      { type: 'success', message: 'ana is recorded as running their own node.' },
    ]);
  });

  it('says whom the doorway named when it is somebody else', async () => {
    const [said, ...more] = await record({ status: 'graduated', identifier: 'ben' });
    expect(more).toEqual([]);
    expect(said.type).toBe('warning');
    expect(said.message).toContain('recorded ben');
    expect(said.message).toContain('not ana');
  });

  it('claims nobody when the doorway names nobody', async () => {
    const [said, ...more] = await record({ status: 'graduated' });
    expect(more).toEqual([]);
    expect(said.type).toBe('warning');
    expect(said.message).toContain('did not say whom');
  });
});
