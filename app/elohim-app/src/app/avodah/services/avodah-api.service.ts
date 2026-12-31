import { inject, Injectable } from '@angular/core';

import { catchError } from 'rxjs/operators';

import { firstValueFrom, forkJoin, of, throwError } from 'rxjs';

import { ContentNode, ContentRelationshipType } from '@app/lamad/models/content-node.model';

import { UpdateContentPatch } from '../../elohim/interfaces';
import {
  SignedInPersonService,
  type SignedInPerson,
} from '../../elohim/services/signed-in-person.service';
import { StorageApiService } from '../../elohim/services/storage-api.service';
import { isSettledAnswer } from '../../elohim/utils/request-failure';
import { isAssignedTo, parseWorkStoryMeta } from '../models/work-story.model';

import type { ContentWithTagsView } from '@elohim/storage-client/generated';

const STORY = 'work-story';
const PROJECT = 'work-project';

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
  private readonly me = inject(SignedInPersonService);

  async getProjects(): Promise<ContentNode[]> {
    const views = await firstValueFrom(this.storageApi.getContents({ contentType: PROJECT }));
    return views.map(toContentNode);
  }

  async getStoriesForProject(projectId: string): Promise<ContentNode[]> {
    const views = await firstValueFrom(this.storageApi.getContents({ contentType: STORY }));
    return views
      .filter(v => ((v.metadata ?? {}) as ContentNode['metadata'])['projectId'] === projectId)
      .map(toContentNode);
  }

  /** Every story given to this person, in any project they can read. */
  async getStoriesAssignedTo(person: SignedInPerson): Promise<ContentNode[]> {
    const views = await firstValueFrom(this.storageApi.getContents({ contentType: STORY }));
    return views
      .map(toContentNode)
      .filter(story => isAssignedTo(parseWorkStoryMeta(story.metadata), person));
  }

  async updateStoryStatus(storyId: string, status: string): Promise<void> {
    await firstValueFrom(this.storageApi.updateContent(storyId, { metadata: { status } }));
  }

  /**
   * Record that the signed-in person did this work.
   *
   * subject: avodah-domain-gospel (a finished story is a contribution event). The
   * node refuses an event that names nobody. Like every other completion in the
   * app, this one names the person who did it on both sides.
   */
  async recordWork(storyId: string): Promise<void> {
    const { humanId } = this.me.require();
    await firstValueFrom(
      this.storageApi.createEconomicEvent({
        action: 'work',
        provider: humanId,
        receiver: humanId,
        contentId: storyId,
      })
    );
  }

  async updateStoryField(storyId: string, patch: UpdateContentPatch): Promise<void> {
    await firstValueFrom(this.storageApi.updateContent(storyId, patch));
  }

  async createStory(projectId: string, title: string, status = 'backlog'): Promise<ContentNode> {
    // eslint-disable-next-line sonarjs/pseudo-random -- ID suffix for local uniqueness, not security
    const id = `story-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const view = await firstValueFrom(
      this.storageApi.createContent({
        id,
        title,
        schemaVersion: 1,
        contentType: STORY,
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
    const contents = await this.getContentByIds(relationships.map(r => r.targetId));
    return relationships.flatMap((r, index) => {
      const content = contents[index];
      return content ? [{ relationshipId: r.id, content }] : [];
    });
  }

  /**
   * Read each item by its id, in the order asked. Null stands for one that is gone
   * or held from this person; any other failure is the caller's.
   */
  async getContentByIds(ids: string[]): Promise<(ContentNode | null)[]> {
    if (ids.length === 0) return [];
    const views = await firstValueFrom(
      forkJoin(
        ids.map(id =>
          this.storageApi
            .getContent(id)
            .pipe(
              catchError(error => (isSettledAnswer(error) ? of(null) : throwError(() => error)))
            )
        )
      )
    );
    return views.map(view => (view ? toContentNode(view) : null));
  }

  /** Content whose title or description holds these words, leaving out projects and stories. */
  async findContent(words: string): Promise<ContentNode[]> {
    const views = await firstValueFrom(this.storageApi.getContents({ search: words }));
    return views
      .map(toContentNode)
      .filter(c => c.contentType !== STORY && c.contentType !== PROJECT);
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
