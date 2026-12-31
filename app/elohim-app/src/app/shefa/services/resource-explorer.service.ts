/**
 * ResourceExplorerService - Shefa's "Folders" lens: everything in the commons,
 * sorted by kind.
 *
 * Learning content is the only resource with a data source today, so the first
 * level is its kinds. The other categories are named in
 * RESOURCE_CATEGORIES_NOT_HERE_YET and hold no folders, because an empty folder
 * would say "you have none" about something nobody has counted.
 */

import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';

import { catchError, map, shareReplay, switchMap } from 'rxjs/operators';

import { forkJoin, Observable, of, throwError } from 'rxjs';

import { LensRegistryService } from '@app/elohim/services/lens-registry.service';
import { StorageApiService } from '@app/elohim/services/storage-api.service';
import { readList } from '@app/elohim/utils/list-answer';

import { HouseholdDevicesService } from './household-devices.service';

import type {
  ExplorerBreadcrumb,
  ExplorerNode,
  LensProvider,
  ResourceCategory,
} from '../models/resource-explorer.model';
import type { StewardshipAllocationView } from '@elohim/storage-client/generated';

/** The part of a content record the explorer shows. */
interface Entry {
  id: string;
  title: string;
  description?: string | null;
  contentType: string;
}

/** What a household has agreed to look after. */
export interface HouseholdCare {
  householdId: string;
  items: {
    contentId: string;
    /** Null when the item is not among those this person can read. */
    title: string | null;
    /** The household's part of the stewardship, from 0 to 1. */
    share: number;
  }[];
}

interface KindFolder {
  key: string;
  title: string;
  /** Material Symbols or concept name for <elohim-icon>. */
  icon: string;
  /** What is inside, in one plain line. */
  about: string;
  types: string[];
}

const KIND_FOLDERS: KindFolder[] = [
  {
    key: 'articles',
    title: 'Articles',
    icon: 'article',
    about: 'Things to read: articles, concepts, references and longer stories.',
    types: ['concept', 'epic', 'article', 'reference', 'example', 'feature'],
  },
  {
    key: 'media',
    title: 'Books, films and audio',
    icon: 'movie',
    about: 'Longer things to read, watch or listen to.',
    types: ['book', 'book-chapter', 'video', 'audio', 'documentary', 'podcast'],
  },
  {
    key: 'courses',
    title: 'Courses',
    icon: 'learning',
    about: 'Lessons and learning paths to follow step by step.',
    types: ['lesson', 'path'],
  },
  {
    key: 'assessments',
    title: 'Assessments',
    icon: 'quiz',
    about: 'Questions to check what you know, or to learn about yourself.',
    types: ['assessment', 'quiz', 'discovery-assessment'],
  },
  {
    key: 'activities',
    title: 'Activities',
    icon: 'exercise',
    about: 'Exercises, reflections and discussions to do.',
    types: ['exercise', 'reflection', 'discussion', 'activity', 'practice', 'simulation'],
  },
  {
    key: 'scenarios',
    title: 'Scenarios',
    icon: 'checklist',
    about: 'Worked examples of how something should go.',
    types: ['scenario'],
  },
  {
    key: 'people',
    title: 'People',
    icon: 'person',
    about: 'People, and the roles they take on.',
    types: ['human', 'role', 'contributor'],
  },
  {
    key: 'collectives',
    title: 'Collectives',
    icon: 'community',
    about: 'Households, neighborhoods and organizations.',
    types: ['collective', 'community'],
  },
  {
    key: 'apps',
    title: 'Apps',
    icon: 'desktop_windows',
    about: 'Programs you can open here.',
    types: ['application'],
  },
];

/** Holds every kind no folder above names, so nothing in the commons is out of reach. */
const OTHER_FOLDER: KindFolder = {
  key: 'other',
  title: 'Everything else',
  icon: 'folder_open',
  about: 'Kinds of content that have no folder of their own.',
  types: [],
};

/** Categories the explorer cannot hold yet, by the name a person would use. */
export const RESOURCE_CATEGORIES_NOT_HERE_YET: { category: ResourceCategory; title: string }[] = [
  { category: 'compute', title: 'Computing power' },
  { category: 'storage', title: 'Storage' },
  { category: 'property', title: 'Property' },
  { category: 'energy', title: 'Energy' },
  { category: 'knowledge', title: 'Knowledge' },
  { category: 'financial', title: 'Money' },
];

const ROOT: ExplorerBreadcrumb = { id: null, title: 'Resources' };
const KIND_PREFIX = 'type:';
const CONTENT_FOLDER = 'category:content';

/** How long one reading of the commons serves the moves from folder to folder. */
const FRESH_MS = 5 * 60_000;

function folderFor(contentType: string): KindFolder {
  return KIND_FOLDERS.find(f => f.types.includes(contentType)) ?? OTHER_FOLDER;
}

function folderAt(folderId: string): KindFolder | undefined {
  if (!folderId.startsWith(KIND_PREFIX)) return undefined;
  const key = folderId.slice(KIND_PREFIX.length);
  return [...KIND_FOLDERS, OTHER_FOLDER].find(f => f.key === key);
}

@Injectable({ providedIn: 'root' })
export class ResourceExplorerService implements LensProvider {
  private readonly lensRegistry = inject(LensRegistryService);
  private readonly storageApi = inject(StorageApiService);
  private readonly http = inject(HttpClient);
  private readonly households = inject(HouseholdDevicesService);

  readonly type = 'folders';
  readonly label = 'By kind';
  readonly icon = 'folder';
  readonly description = 'Browse the commons by kind of content';
  readonly appliesTo: ResourceCategory[] = ['content'];

  private reading: { at: number; entries$: Observable<Entry[]> } | null = null;

  constructor() {
    // Self-register with the lens registry
    this.lensRegistry.register(this);
  }

  /** The kinds that hold something, each with how many. Fails when the commons cannot be read. */
  getTree(): Observable<ExplorerNode[]> {
    return this.entries().pipe(
      map(entries => {
        const counts = new Map<string, number>();
        for (const entry of entries) {
          const { key } = folderFor(entry.contentType);
          counts.set(key, (counts.get(key) ?? 0) + 1);
        }
        return [...KIND_FOLDERS, OTHER_FOLDER]
          .filter(folder => counts.has(folder.key))
          .map((folder, order) => ({
            id: `${KIND_PREFIX}${folder.key}`,
            title: folder.title,
            description: folder.about,
            nodeType: 'folder' as const,
            folderLevel: 'type' as const,
            resourceCategory: 'content' as const,
            parentId: null,
            childIds: [],
            itemCount: counts.get(folder.key) ?? 0,
            icon: folder.icon,
            order,
          }));
      })
    );
  }

  /** What a folder holds. Empty for a folder this lens does not have. */
  getChildren(folderId: string): Observable<ExplorerNode[]> {
    // Earlier addresses named content as a folder of its own. It is the first level now.
    if (folderId === CONTENT_FOLDER) return this.getTree();

    const folder = folderAt(folderId);
    if (!folder) return of([]);
    return this.entries().pipe(
      map(entries =>
        entries
          .filter(entry => folderFor(entry.contentType) === folder)
          .map((entry, order) => ({
            id: `file:${entry.id}`,
            title: entry.title || 'Untitled',
            description: entry.description ?? '',
            nodeType: 'file' as const,
            resourceCategory: 'content' as const,
            resourceId: entry.id,
            contentType: entry.contentType,
            parentId: folderId,
            childIds: [],
            itemCount: 0,
            icon: folder.icon,
            order,
          }))
      )
    );
  }

  /** The way back from a folder. Only the root for a folder this lens does not have. */
  getBreadcrumbs(nodeId: string): Observable<ExplorerBreadcrumb[]> {
    const folder = folderAt(nodeId);
    return of(folder ? [ROOT, { id: nodeId, title: folder.title }] : [ROOT]);
  }

  /** What this person's household looks after, or null when they are in no household. */
  getHouseholdCare(humanId: string): Observable<HouseholdCare | null> {
    return this.households.resolveHouseholdId(humanId).pipe(
      switchMap(householdId => {
        if (!householdId) return of(null);
        const held = `/api/v1/households/${encodeURIComponent(householdId)}/stewardship-allocations`;
        return forkJoin([this.http.get<unknown>(held), this.entries()]).pipe(
          map(([answer, entries]) => {
            const titles = new Map(entries.map(entry => [entry.id, entry.title]));
            return {
              householdId,
              items: readList<StewardshipAllocationView>(answer).map(allocation => ({
                contentId: allocation.contentId,
                title: titles.get(allocation.contentId) ?? null,
                share: allocation.allocationRatio,
              })),
            };
          })
        );
      })
    );
  }

  /** Read the commons again on the next request (call when content changes). */
  invalidateCache(): void {
    this.reading = null;
  }

  private entries(): Observable<Entry[]> {
    if (!this.reading || Date.now() - this.reading.at > FRESH_MS) {
      const entries$ = this.storageApi.getContents().pipe(
        catchError((error: unknown) => {
          // A failed read is never kept: the next request asks again.
          this.reading = null;
          return throwError(() => error);
        }),
        shareReplay(1)
      );
      this.reading = { at: Date.now(), entries$ };
    }
    return this.reading.entries$;
  }
}
