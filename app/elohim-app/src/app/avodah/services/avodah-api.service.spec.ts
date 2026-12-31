import { describe, it, expect, beforeEach, vi } from 'vitest';
import { TestBed } from '@angular/core/testing';
import { of, throwError } from 'rxjs';

import { SignedInPersonService } from '../../elohim/services/signed-in-person.service';
import { StorageApiService } from '../../elohim/services/storage-api.service';
import { RequestFailure } from '../../elohim/utils/request-failure';
import { AvodahApiService } from './avodah-api.service';

const ME = { humanId: 'human-ada', agentPubKey: null, displayName: 'Ada' };

const MOCK_PROJECT_VIEW = {
  id: 'proj-1',
  appId: 'lamad',
  contentType: 'work-project',
  title: 'Test Project',
  description: null,
  contentFormat: 'text',
  contentBody: null,
  blobCid: null,
  blobCid: null,
  contentSizeBytes: null,
  reach: 'private',
  validationStatus: 'approved',
  createdBy: null,
  createdAt: '2026-01-01T00:00:00Z',
  updatedAt: '2026-01-01T00:00:00Z',
  metadata: { columns: [], visibility: 'private', memberIds: [] },
  tags: ['household'],
};

const MOCK_RELATIONSHIP = {
  id: 'rel-1',
  sourceId: 'story-1',
  targetId: 'concept-abc',
  relationshipType: 'ATTACHED_TO',
  confidence: 1,
  inferenceSource: 'author',
  metadata: null,
  createdAt: '2026-01-01T00:00:00Z',
  updatedAt: '2026-01-01T00:00:00Z',
};

const MOCK_STORY_VIEW = {
  id: 'story-1',
  appId: 'lamad',
  contentType: 'work-story',
  title: 'Fix the fence',
  description: null,
  contentFormat: 'text',
  contentBody: null,
  blobCid: null,
  blobCid: null,
  contentSizeBytes: null,
  reach: 'private',
  validationStatus: 'approved',
  createdBy: null,
  createdAt: '2026-01-01T00:00:00Z',
  updatedAt: '2026-01-01T00:00:00Z',
  metadata: { projectId: 'proj-1', status: 'todo', visibility: 'private', priority: 'high' },
  tags: [],
};

describe('AvodahApiService', () => {
  let service: AvodahApiService;
  let storageSpy: {
    getContent: ReturnType<typeof vi.fn>;
    getContents: ReturnType<typeof vi.fn>;
    updateContent: ReturnType<typeof vi.fn>;
    createContent: ReturnType<typeof vi.fn>;
    createEconomicEvent: ReturnType<typeof vi.fn>;
    getRelationships: ReturnType<typeof vi.fn>;
    createRelationship: ReturnType<typeof vi.fn>;
    deleteRelationship: ReturnType<typeof vi.fn>;
  };

  beforeEach(() => {
    storageSpy = {
      getContent: vi.fn(),
      getContents: vi.fn(),
      updateContent: vi.fn().mockReturnValue(of(MOCK_STORY_VIEW)),
      createContent: vi.fn().mockReturnValue(of(MOCK_PROJECT_VIEW)),
      createEconomicEvent: vi.fn().mockReturnValue(of({})),
      getRelationships: vi.fn(),
      createRelationship: vi.fn().mockReturnValue(of({ id: 'rel-1' })),
      deleteRelationship: vi.fn().mockReturnValue(of(undefined)),
    };

    TestBed.configureTestingModule({
      providers: [
        AvodahApiService,
        { provide: StorageApiService, useValue: storageSpy },
        { provide: SignedInPersonService, useValue: { require: () => ME } },
      ],
    });
    service = TestBed.inject(AvodahApiService);
  });

  it('getProjects fetches work-project content type', async () => {
    storageSpy.getContents.mockReturnValue(of([MOCK_PROJECT_VIEW]));
    const projects = await service.getProjects();
    expect(storageSpy.getContents).toHaveBeenCalledWith({ contentType: 'work-project' });
    expect(projects[0].contentType).toBe('work-project');
    expect(projects[0].id).toBe('proj-1');
  });

  it('getStoriesForProject fetches work-story and filters by projectId', async () => {
    storageSpy.getContents.mockReturnValue(of([MOCK_STORY_VIEW]));
    const stories = await service.getStoriesForProject('proj-1');
    expect(storageSpy.getContents).toHaveBeenCalledWith({ contentType: 'work-story' });
    expect(stories).toHaveLength(1);
    expect(stories[0].id).toBe('story-1');
  });

  it('getStoriesForProject excludes stories from other projects', async () => {
    const otherStory = {
      ...MOCK_STORY_VIEW,
      id: 'story-other',
      metadata: { ...MOCK_STORY_VIEW.metadata, projectId: 'proj-99' },
    };
    storageSpy.getContents.mockReturnValue(of([MOCK_STORY_VIEW, otherStory]));
    const stories = await service.getStoriesForProject('proj-1');
    expect(stories).toHaveLength(1);
    expect(stories[0].id).toBe('story-1');
  });

  it('updateStoryStatus patches metadata.status', async () => {
    await service.updateStoryStatus('story-1', 'in-progress');
    expect(storageSpy.updateContent).toHaveBeenCalledWith('story-1', {
      metadata: { status: 'in-progress' },
    });
  });

  it('updateStoryStatus records no work by itself', async () => {
    await service.updateStoryStatus('story-1', 'in-progress');
    expect(storageSpy.createEconomicEvent).not.toHaveBeenCalled();
  });

  it('recordWork names the person who did it, which the node requires', async () => {
    await service.recordWork('story-1');
    expect(storageSpy.createEconomicEvent).toHaveBeenCalledWith({
      action: 'work',
      provider: ME.humanId,
      receiver: ME.humanId,
      contentId: 'story-1',
    });
  });

  it('updateStoryField patches via storageApi', async () => {
    await service.updateStoryField('story-1', { title: 'New title' });
    expect(storageSpy.updateContent).toHaveBeenCalledWith('story-1', { title: 'New title' });
  });

  it('getAttachments fetches ATTACHED_TO relationships and resolves content', async () => {
    storageSpy.getRelationships.mockReturnValue(of([MOCK_RELATIONSHIP]));
    storageSpy.getContent.mockReturnValue(
      of({
        ...MOCK_STORY_VIEW,
        id: 'concept-abc',
        contentType: 'concept',
        title: 'Test Concept',
      })
    );
    const attachments = await service.getAttachments('story-1');
    expect(storageSpy.getContent).toHaveBeenCalledWith('concept-abc');
    expect(storageSpy.getRelationships).toHaveBeenCalledWith({
      sourceId: 'story-1',
      relationshipType: 'ATTACHED_TO',
    });
    expect(attachments).toHaveLength(1);
    expect(attachments[0].content.id).toBe('concept-abc');
  });

  it('getAttachments leaves out what is withheld and reports what failed', async () => {
    storageSpy.getRelationships.mockReturnValue(of([MOCK_RELATIONSHIP]));

    storageSpy.getContent.mockReturnValue(throwError(() => new RequestFailure('held', 403)));
    expect(await service.getAttachments('story-1')).toEqual([]);

    storageSpy.getContent.mockReturnValue(throwError(() => new RequestFailure('down', 503)));
    await expect(service.getAttachments('story-1')).rejects.toThrow('down');
  });

  it('attachContent creates ATTACHED_TO relationship', async () => {
    storageSpy.createRelationship.mockReturnValue(of(MOCK_RELATIONSHIP));
    await service.attachContent('story-1', 'concept-abc');
    expect(storageSpy.createRelationship).toHaveBeenCalledWith(
      expect.objectContaining({
        sourceId: 'story-1',
        targetId: 'concept-abc',
        relationshipType: 'ATTACHED_TO',
      })
    );
  });

  it('detachContent deletes relationship', async () => {
    await service.detachContent('rel-1');
    expect(storageSpy.deleteRelationship).toHaveBeenCalledWith('rel-1');
  });

  it('createStory creates a work-story via storageApi', async () => {
    storageSpy.createContent.mockReturnValue(of(MOCK_STORY_VIEW));
    const result = await service.createStory('proj-1', 'New task', 'todo');
    expect(storageSpy.createContent).toHaveBeenCalledWith(
      expect.objectContaining({
        title: 'New task',
        contentType: 'work-story',
        metadata: expect.objectContaining({ projectId: 'proj-1', status: 'todo' }),
      })
    );
    expect(result.id).toBe('story-1');
  });
});
