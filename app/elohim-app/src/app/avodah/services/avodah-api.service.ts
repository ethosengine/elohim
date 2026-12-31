import { inject, Injectable } from '@angular/core';

import { catchError } from 'rxjs/operators';

import { firstValueFrom, forkJoin, of, throwError } from 'rxjs';

import { ContentNode, ContentRelationshipType } from '@app/lamad/models/content-node.model';

import { UpdateContentPatch } from '../../elohim/interfaces';
import { StorageApiService } from '../../elohim/services/storage-api.service';
import { isSettledAnswer } from '../../elohim/utils/request-failure';
import { WorkStoryStatus } from '../models/work-story.model';

import type { ContentWithTagsView } from '@elohim/storage-client/generated';

function toContentNode(view: ContentWithTagsView): ContentNode {
  return {
    id: view.id,
    contentType: view.contentType as ContentNode['contentType'],
    title: view.title,
    description: view.description ?? '',
    content: view.contentBody ?? '',
    contentFormat: view.contentFormat as ContentNode['contentFormat'],
    tags: view.tags ?? [],
    relatedNodeIds: [],
    metadata: (view.metadata ?? {}) as ContentNode['metadata'],
    createdAt: view.createdAt,
    updatedAt: view.updatedAt,
  };
}

@Injectable({ providedIn: 'root' })
export class AvodahApiService {
  private readonly storageApi = inject(StorageApiService);

  async getProjects(): Promise<ContentNode[]> {
    const views = await firstValueFrom(
      this.storageApi.getContents({ contentType: 'work-project' })
    );
    return views.map(toContentNode);
  }

  async getStoriesForProject(projectId: string): Promise<ContentNode[]> {
    const views = await firstValueFrom(this.storageApi.getContents({ contentType: 'work-story' }));
    return views
      .filter(v => ((v.metadata ?? {}) as ContentNode['metadata'])['projectId'] === projectId)
      .map(toContentNode);
  }

  async updateStoryStatus(storyId: string, status: string, isTerminal = false): Promise<void> {
    await firstValueFrom(this.storageApi.updateContent(storyId, { metadata: { status } }));
    if (isTerminal) {
      await firstValueFrom(
        this.storageApi.createEconomicEvent({
          action: 'work',
          contentId: storyId,
        } as never)
      );
    }
  }

  async updateStoryField(storyId: string, patch: UpdateContentPatch): Promise<void> {
    await firstValueFrom(this.storageApi.updateContent(storyId, patch));
  }

  async createStory(
    projectId: string,
    title: string,
    status: WorkStoryStatus = 'backlog'
  ): Promise<ContentNode> {
    // eslint-disable-next-line sonarjs/pseudo-random -- ID suffix for local uniqueness, not security
    const id = `story-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const view = await firstValueFrom(
      this.storageApi.createContent({
        id,
        title,
        schemaVersion: 1,
        contentType: 'work-story',
        contentFormat: 'text',
        reach: 'private',
        metadata: {
          projectId,
          status,
          visibility: 'private',
          priority: 'medium',
        },
        tags: [],
      } as never)
    );
    return toContentNode(view);
  }

  /**
   * What is attached to a story. Each attachment is read by its own id. One that is
   * gone or held from this person is left out; any other failure is the caller's.
   */
  async getAttachments(
    storyId: string
  ): Promise<{ relationshipId: string; content: ContentNode }[]> {
    const relationships = await firstValueFrom(
      this.storageApi.getRelationships({
        sourceId: storyId,
        relationshipType: ContentRelationshipType.ATTACHED_TO,
      })
    );
    if (relationships.length === 0) return [];

    const views = await firstValueFrom(
      forkJoin(
        relationships.map(r =>
          this.storageApi
            .getContent(r.targetId)
            .pipe(
              catchError(error => (isSettledAnswer(error) ? of(null) : throwError(() => error)))
            )
        )
      )
    );
    return relationships.flatMap((r, index) => {
      const view = views[index];
      return view ? [{ relationshipId: r.id, content: toContentNode(view) }] : [];
    });
  }

  async attachContent(storyId: string, contentId: string): Promise<void> {
    await firstValueFrom(
      this.storageApi.createRelationship({
        sourceId: storyId,
        targetId: contentId,
        relationshipType: ContentRelationshipType.ATTACHED_TO,
        confidence: 1,
        inferenceSource: 'author',
      })
    );
  }

  async detachContent(relationshipId: string): Promise<void> {
    await firstValueFrom(this.storageApi.deleteRelationship(relationshipId));
  }
}
