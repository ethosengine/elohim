import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';

import { DEFAULT_HTTP_CONFIG } from '../core/http/http-config';
import { DoorwayAdminService } from './doorway-admin.service';

describe('DoorwayAdminService', () => {
  let service: DoorwayAdminService;
  let http: HttpTestingController;

  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [provideHttpClient(), provideHttpClientTesting()],
    });
    service = TestBed.inject(DoorwayAdminService);
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    http.verify();
    vi.useRealTimers();
  });

  const refuse = { status: 403, statusText: 'Forbidden' };
  const fail = { status: 500, statusText: 'Internal Server Error' };

  it('says a list was refused, and does not ask twice', async () => {
    vi.useFakeTimers();
    const read = service.listUsers();
    http.expectOne('/admin/users').flush({ error: 'Admin permission required' }, refuse);
    await vi.advanceTimersByTimeAsync(5000);
    expect(await read).toEqual({ kind: 'refused', status: 403 });
  });

  it('tries a failed read once more before saying so', async () => {
    vi.useFakeTimers();
    const read = service.getPipeline();
    http.expectOne('/admin/pipeline').flush(null, fail);
    await vi.advanceTimersByTimeAsync(5000);
    http.expectOne('/admin/pipeline').flush(null, fail);
    expect(await read).toEqual({ kind: 'failed', status: 500 });
  });

  it('always sends a read a person asked for, however many failed before', async () => {
    for (let i = 0; i < DEFAULT_HTTP_CONFIG.circuitBreaker.failureThreshold; i++) {
      const read = service.getNodes();
      http.expectOne('/admin/nodes').flush(null, fail);
      await read;
    }
    expect(await service.getNodes()).toEqual({ kind: 'failed', status: null });
    http.expectNone('/admin/nodes');

    const asked = service.getNodes({ asked: true });
    http.expectOne('/admin/nodes').flush({ nodes: [], total: 0, byStatus: {} });
    expect((await asked).kind).toBe('ok');
  });

  it('records a graduation by agent key, and says whom the doorway recorded', async () => {
    const write = service.recordAsGraduated('uhCAk/key+1');
    http
      .expectOne('/admin/graduation/force/uhCAk%2Fkey%2B1')
      .flush({ status: 'graduated', identifier: 'ana' });
    expect(await write).toMatchObject({ kind: 'done', recorded: 'ana' });
  });
});
