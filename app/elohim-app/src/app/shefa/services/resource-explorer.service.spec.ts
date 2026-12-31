import { provideHttpClient } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';

import { firstValueFrom, of, throwError } from 'rxjs';

import { LensRegistryService } from '@app/elohim/services/lens-registry.service';
import { StorageApiService } from '@app/elohim/services/storage-api.service';

import { ResourceExplorerService } from './resource-explorer.service';

const entry = (id: string, contentType: string, title = id) => ({ id, title, contentType });

describe('ResourceExplorerService', () => {
  let service: ResourceExplorerService;
  let lensRegistry: LensRegistryService;
  const getContents = vi.fn();

  beforeEach(() => {
    getContents
      .mockReset()
      .mockReturnValue(
        of([
          entry('a1', 'article'),
          entry('a2', 'article'),
          entry('a3', 'article'),
          entry('c1', 'concept'),
          entry('c2', 'concept', ''),
          entry('q1', 'assessment'),
          entry('v1', 'element-registry'),
        ])
      );
    TestBed.configureTestingModule({
      providers: [provideHttpClient(), { provide: StorageApiService, useValue: { getContents } }],
    });
    lensRegistry = TestBed.inject(LensRegistryService);
    service = TestBed.inject(ResourceExplorerService);
  });

  it('should self-register with the lens registry', () => {
    expect(lensRegistry.getProvider('folders')).toBe(service);
    expect(service.appliesTo).toContain('content');
  });

  it('counts what is in each folder, and shows only folders that hold something', async () => {
    const nodes = await firstValueFrom(service.getTree());
    expect(nodes.map(n => [n.title, n.itemCount])).toEqual([
      ['Articles', 5],
      ['Assessments', 1],
      ['Everything else', 1],
    ]);
  });

  it('keeps every item within reach: the folders together hold all of them', async () => {
    const folders = await firstValueFrom(service.getTree());
    const held = await Promise.all(folders.map(f => firstValueFrom(service.getChildren(f.id))));
    expect(
      held
        .flat()
        .map(n => n.resourceId)
        .sort((a, b) => String(a).localeCompare(String(b)))
    ).toEqual(['a1', 'a2', 'a3', 'c1', 'c2', 'q1', 'v1']);
  });

  it('never shows an id in place of a missing title', async () => {
    const articles = await firstValueFrom(service.getChildren('type:articles'));
    expect(articles.find(n => n.resourceId === 'c2')?.title).toBe('Untitled');
  });

  it('should return empty for unknown folder IDs', async () => {
    expect(await firstValueFrom(service.getChildren('unknown:xyz'))).toEqual([]);
    expect(await firstValueFrom(service.getChildren('category:compute'))).toEqual([]);
  });

  it('leads back to Resources from a folder, and stays there for an unknown one', async () => {
    const trail = await firstValueFrom(service.getBreadcrumbs('type:articles'));
    expect(trail.map(c => c.title)).toEqual(['Resources', 'Articles']);
    expect(trail[0].id).toBeNull();
    expect(await firstValueFrom(service.getBreadcrumbs('file:whatever'))).toHaveLength(1);
  });

  it('reads the commons once for many folders, and again when told it changed', async () => {
    await firstValueFrom(service.getTree());
    await firstValueFrom(service.getChildren('type:articles'));
    expect(getContents).toHaveBeenCalledTimes(1);
    service.invalidateCache();
    await firstValueFrom(service.getTree());
    expect(getContents).toHaveBeenCalledTimes(2);
  });

  it('passes a failed read on and does not keep it', async () => {
    getContents.mockReturnValue(throwError(() => new Error('down')));
    await expect(firstValueFrom(service.getTree())).rejects.toThrow('down');
    getContents.mockReturnValue(of([entry('a1', 'article')]));
    expect(await firstValueFrom(service.getTree())).toHaveLength(1);
  });
});
