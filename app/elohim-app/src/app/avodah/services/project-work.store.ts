import { computed, inject, Injectable, signal } from '@angular/core';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { failureKind } from '@app/elohim/utils/request-failure';

import {
  DEFAULT_BOARD_COLUMNS,
  parseWorkProjectMeta,
  type BoardColumn,
} from '../models/work-project.model';
import { isAssignedTo, parseWorkStoryMeta } from '../models/work-story.model';

import { AvodahApiService } from './avodah-api.service';

import type { UpdateContentPatch } from '@app/elohim/interfaces';
import type { ContentNode } from '@app/lamad/models/content-node.model';

export type WorkState = 'loading' | 'ready' | 'not-found' | 'could-not-load';

type StoryChange = Pick<UpdateContentPatch, 'title' | 'description' | 'metadata'>;

function changed(story: ContentNode, change: StoryChange): ContentNode {
  return {
    ...story,
    ...change,
    metadata: { ...story.metadata, ...change.metadata },
  } as ContentNode;
}

/** The values a change is about to replace, as the change that would put them back. */
function undoOf(story: ContentNode, change: StoryChange): StoryChange {
  const undo: StoryChange = {};
  if (change.title !== undefined) undo.title = story.title;
  if (change.description !== undefined) undo.description = story.description;
  if (change.metadata) {
    const held = story.metadata as Record<string, unknown>;
    undo.metadata = Object.fromEntries(Object.keys(change.metadata).map(k => [k, held[k]]));
  }
  return undo;
}

/**
 * One project and its stories, for the page that provides it.
 *
 * Every page changes stories through here, so moving a story to Done does the
 * same thing from the board, the task list and the story itself. A change shows
 * at once; when it cannot be saved it is put back, and `notice` says so.
 */
@Injectable()
export class ProjectWorkStore {
  private readonly api = inject(AvodahApiService);
  private readonly me = inject(SignedInPersonService);
  private projectId = '';
  private opening = 0;

  readonly state = signal<WorkState>('loading');
  readonly project = signal<ContentNode | null>(null);
  readonly stories = signal<ContentNode[]>([]);

  /** What the last change did, in a sentence for the person who made it. */
  readonly notice = signal('');

  readonly columns = computed<BoardColumn[]>(() => {
    const project = this.project();
    const own = project ? parseWorkProjectMeta(project.metadata).columns : undefined;
    return own?.length ? (own as BoardColumn[]) : DEFAULT_BOARD_COLUMNS;
  });

  /** Where finished work goes, when this board has such a column. */
  readonly doneColumn = computed(() => this.columns().find(c => c.isTerminal));

  async open(projectId: string): Promise<void> {
    this.projectId = projectId;
    const opening = ++this.opening;
    this.state.set('loading');
    this.notice.set('');
    try {
      const [[project], stories] = await Promise.all([
        this.api.getContentByIds([projectId]),
        this.api.getStoriesForProject(projectId),
      ]);
      if (opening !== this.opening) return;
      const found = project?.contentType === 'work-project' ? project : null;
      this.project.set(found);
      this.stories.set(stories);
      this.state.set(found ? 'ready' : 'not-found');
    } catch {
      if (opening === this.opening) this.state.set('could-not-load');
    }
  }

  async reload(): Promise<void> {
    return this.open(this.projectId);
  }

  /** Change a story. False when it was not saved, and the story is as it was. */
  async save(story: ContentNode, change: StoryChange): Promise<boolean> {
    return this.write(story, change, async () => this.api.updateStoryField(story.id, change));
  }

  /** Move a story to a column. Arriving in the finished column also records the work. */
  async move(story: ContentNode, status: string): Promise<void> {
    if (parseWorkStoryMeta(story.metadata).status === status) return;
    const saved = await this.write(story, { metadata: { status } }, async () =>
      this.api.updateStoryStatus(story.id, status)
    );
    if (!saved) return;

    const column = this.columns().find(c => c.id === status);
    const moved = `“${story.title}” is now in ${column?.name ?? 'another column'}.`;
    this.notice.set(column?.isTerminal ? `${moved} ${await this.recordWork(story)}` : moved);
  }

  /**
   * Add a story to this project. False when the node did not take it.
   *
   * It joins the board only once it has been read back: the node can take a story
   * and still hold it from this person, and then it would be gone on the next visit.
   */
  async add(title: string, status: string): Promise<boolean> {
    let sent: ContentNode;
    try {
      sent = await this.api.createStory(this.projectId, title, status);
    } catch (error) {
      this.notice.set(this.notSaved(error, 'The story was not added.'));
      return false;
    }
    const story = await this.readBack(sent.id);
    if (story) this.stories.update(all => [...all, story]);
    this.notice.set(
      story ? `“${title}” was added.` : `“${title}” was sent, but it cannot be shown here yet.`
    );
    return true;
  }

  private async readBack(storyId: string): Promise<ContentNode | null> {
    try {
      const [story] = await this.api.getContentByIds([storyId]);
      return story ?? null;
    } catch {
      return null;
    }
  }

  private async recordWork(story: ContentNode): Promise<string> {
    const meta = parseWorkStoryMeta(story.metadata);
    // The record names whoever makes it, so nobody records another person's work as their own.
    if (meta.assigneeId && !isAssignedTo(meta, this.me.person())) {
      return 'No work was recorded, because the story was given to someone else.';
    }
    try {
      await this.api.recordWork(story.id);
      return 'Your work was recorded.';
    } catch {
      return 'Your work could not be recorded. To try again, move the story back and finish it once more.';
    }
  }

  private async write(
    story: ContentNode,
    change: StoryChange,
    send: () => Promise<void>
  ): Promise<boolean> {
    const undo = undoOf(story, change);
    this.notice.set('');
    this.replace(story.id, change);
    try {
      await send();
      return true;
    } catch (error) {
      this.replace(story.id, undo);
      this.notice.set(this.notSaved(error, 'That was not saved, so the story is as it was.'));
      return false;
    }
  }

  private replace(storyId: string, change: StoryChange): void {
    this.stories.update(all => all.map(s => (s.id === storyId ? changed(s, change) : s)));
  }

  private notSaved(error: unknown, outcome: string): string {
    switch (failureKind(error)) {
      case 'not-signed-in':
        return `${outcome} You are no longer signed in.`;
      case 'not-permitted':
        return `${outcome} You are not able to change this project.`;
      default:
        return `${outcome} Try again in a moment.`;
    }
  }
}
