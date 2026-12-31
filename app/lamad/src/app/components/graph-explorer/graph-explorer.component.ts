import { NgTemplateOutlet } from '@angular/common';
import {
  AfterViewInit,
  ChangeDetectionStrategy,
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  effect,
  ElementRef,
  inject,
  OnDestroy,
  OnInit,
  signal,
  viewChild,
} from '@angular/core';
import { ActivatedRoute, RouterModule } from '@angular/router';

// @coverage: 84.6% (2026-03-03)

import { catchError, takeUntil } from 'rxjs/operators';

import * as d3 from 'd3';
import { Subject, forkJoin, of } from 'rxjs';

import { eprToUniversalHref } from '@elohim/service';

import { LAMAD_AGENT, type ILamadAgent } from '../../interfaces/agent.interface';
import { LearningPath, PathIndexEntry } from '../../models/learning-path.model';
import { PathService } from '../../services/path.service';
import { SeoService } from '../../shared/services/seo.service';
import {
  OutlineChapter,
  OutlineLesson,
  OutlineStep,
  pathOutline,
  stepName,
} from '../path-navigator/path-outline';
import { StepRecordsService } from '../path-navigator/step-records.service';

import { type MapMark, type MapNode, placeMap } from './graph-layout';

type PageState = 'ready' | 'choose' | 'loading' | 'empty' | 'not-permitted' | 'could-not-load';

/** Names smaller than this cannot be read, so a large map is scrolled instead of shrunk. */
const SMALLEST_FIT = 0.7;

/** Too narrow for a map beside its own names; the list says the same things. */
const MAP_WIDTH = 768;

/**
 * A learning path drawn as a map: its chapters, their lessons and their steps, with what has
 * been read. The same map can be read as a list.
 *
 * `fromPath` names the path, `focus` the step to open at, `returnStep` the way back. Without
 * a path the page asks for one.
 *
 * Route: /lamad/explore
 */
@Component({
  selector: 'app-graph-explorer',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [NgTemplateOutlet, RouterModule],
  templateUrl: './graph-explorer.component.html',
  styleUrls: ['./graph-explorer.component.css'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GraphExplorerComponent implements OnInit, AfterViewInit, OnDestroy {
  private readonly route = inject(ActivatedRoute);
  private readonly pathService = inject(PathService);
  private readonly agentService: ILamadAgent = inject(LAMAD_AGENT);
  private readonly records = inject(StepRecordsService);
  private readonly seoService = inject(SeoService);
  private readonly destroy$ = new Subject<void>();

  private readonly frame = viewChild<ElementRef<HTMLElement>>('frame');
  private readonly canvas = viewChild<ElementRef<SVGSVGElement>>('canvas');

  readonly marks: MapMark[] = ['unread', 'part-read', 'read', 'held'];

  readonly state = signal<PageState>('loading');
  readonly paths = signal<PathIndexEntry[]>([]);
  readonly path = signal<LearningPath | null>(null);
  readonly view = signal<'map' | 'list'>('map');
  readonly selectedKey = signal<string | null>(null);
  readonly returnStep = signal<number | null>(null);

  /** Where the map has been moved and how far it is zoomed. */
  readonly transform = signal('');

  private readonly readSteps = signal<ReadonlySet<number>>(new Set());
  private readonly opened = signal<ReadonlySet<string>>(new Set());
  private focusId: string | null = null;

  private zoom: d3.ZoomBehavior<SVGSVGElement, unknown> | null = null;
  private resize: ResizeObserver | null = null;

  /** The address names no path, so the page offers the ones there are. */
  readonly choosing = signal(false);

  /** Everything on the map, open or not. */
  readonly root = computed<MapNode | null>(() => {
    const path = this.path();
    if (!path) return null;
    const chapters = pathOutline(path).map(chapter => this.chapterNode(chapter));
    return this.groupNode('path', path.id, path.title, path.description, chapters);
  });

  readonly map = computed(() => {
    const root = this.root();
    return root ? placeMap(root, node => this.isOpen(node)) : null;
  });

  readonly selected = computed(
    () => this.map()?.nodes.find(placed => placed.node.key === this.selectedKey())?.node ?? null
  );

  constructor() {
    // The map is drawn only while it is showing, so zooming is set up each time it appears.
    effect(onCleanup => {
      const svg = this.canvas()?.nativeElement;
      const frame = this.frame()?.nativeElement;
      if (!svg || !frame) return;
      this.startZoom(svg, frame);
      onCleanup(() => {
        this.resize?.disconnect();
        d3.select(svg).on('.zoom', null);
      });
    });
  }

  ngOnInit(): void {
    this.route.queryParams.pipe(takeUntil(this.destroy$)).subscribe(params => {
      const step = Number.parseInt((params['returnStep'] as string) ?? '', 10);
      this.returnStep.set(Number.isNaN(step) ? null : step);
      this.focusId = (params['focus'] as string) ?? null;
      if (params['view'] === 'overview') this.view.set('list');

      const pathId = params['fromPath'] as string | undefined;
      if (pathId) this.loadPath(pathId);
      else this.offerPaths();
    });
  }

  ngAfterViewInit(): void {
    if (globalThis.innerWidth < MAP_WIDTH) this.view.set('list');
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  // =========================================================================
  // Loading
  // =========================================================================

  private offerPaths(): void {
    this.choosing.set(true);
    this.path.set(null);
    this.state.set('loading');
    this.pathService
      .listPaths()
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: index => {
          this.paths.set(index.paths);
          this.state.set(index.paths.length > 0 ? 'choose' : 'empty');
        },
        error: () => this.state.set('could-not-load'),
      });
  }

  private loadPath(pathId: string): void {
    this.choosing.set(false);
    this.path.set(null);
    this.state.set('loading');
    forkJoin({
      path: this.pathService.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId).pipe(catchError(() => of(null))),
    })
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: ({ path, progress }) => {
          this.readSteps.set(new Set(progress?.completedStepIndices));
          this.path.set(path);
          this.state.set(path.steps.length > 0 ? 'ready' : 'empty');
          this.seoService.updateSeo({
            title: `Map of ${path.title}`,
            description: path.description ?? '',
          });
          this.openAtFocus(path);
        },
        error: (err: unknown) => {
          // The loader reports a held path in the error's text; it has no other mark yet.
          const held = err instanceof Error && err.message.startsWith('Path held at');
          this.state.set(held ? 'not-permitted' : 'could-not-load');
        },
      });
  }

  /** Open the way down to the step the person came from, and point it out. */
  private openAtFocus(path: LearningPath): void {
    this.selectedKey.set(null);
    this.opened.set(new Set([`path:${path.id}`]));
    const root = this.root();
    const trail = this.focusId && root ? trailTo(root, this.focusId) : [];
    for (const node of trail) {
      if (node.kind === 'step') this.selectedKey.set(node.key);
      else if (!this.isOpen(node)) this.toggle(node);
    }
  }

  /** The loader keeps a failed read for as long as the page lives, so asking again is a reload. */
  tryAgain(): void {
    globalThis.location.reload();
  }

  // =========================================================================
  // What is on the map
  // =========================================================================

  private chapterNode(chapter: OutlineChapter): MapNode {
    const children = chapter.lessons.flatMap(lesson =>
      lesson.isChapter ? this.stepNodes(lesson) : [this.lessonNode(lesson)]
    );
    return this.groupNode('chapter', chapter.id, chapter.title, chapter.description, children);
  }

  private lessonNode(lesson: OutlineLesson): MapNode {
    return this.groupNode(
      'lesson',
      lesson.id,
      lesson.title,
      lesson.description,
      this.stepNodes(lesson)
    );
  }

  private stepNodes(lesson: OutlineLesson): MapNode[] {
    return lesson.steps.map((step, i) => this.stepNode(step, i + 1));
  }

  private stepNode(step: OutlineStep, position: number): MapNode {
    const record = this.records.get(step.id);
    let mark: MapMark = this.readSteps().has(step.index) ? 'read' : 'unread';
    if (record?.standing === 'held') mark = 'held';
    return {
      key: `step:${step.index}`,
      kind: 'step',
      name: stepName(step, record, position),
      facts: '',
      mark,
      children: [],
      stepIndex: step.index,
      contentId: step.id,
    };
  }

  private groupNode(
    kind: 'path' | 'chapter' | 'lesson',
    id: string,
    name: string,
    description: string | undefined,
    children: MapNode[]
  ): MapNode {
    const steps = stepsIn(children);
    const read = steps.filter(step => step.mark === 'read').length;
    let mark: MapMark = 'unread';
    if (read > 0) mark = read === steps.length ? 'read' : 'part-read';
    const count = steps.length === 1 ? '1 step' : `${steps.length} steps`;
    return {
      key: `${kind}:${id}`,
      kind,
      name,
      description,
      facts: read > 0 ? `${count}, ${read} read` : count,
      mark,
      children,
    };
  }

  isOpen(node: MapNode): boolean {
    return this.opened().has(node.key);
  }

  markWords(mark: MapMark): string {
    const words: Record<MapMark, string> = {
      unread: 'Not read yet',
      'part-read': 'Partly read',
      read: 'Read',
      held: 'Not open to you yet',
    };
    return words[mark];
  }

  /** The same marks, as icons, for the list and the key. */
  markIcon(mark: MapMark): string {
    const icons: Record<MapMark, string> = {
      unread: 'radio_button_unchecked',
      'part-read': 'radio_button_partial',
      read: 'check',
      held: 'lock',
    };
    return icons[mark];
  }

  nodeLabel(node: MapNode): string {
    return [node.name, node.facts, this.markWords(node.mark)].filter(Boolean).join(', ');
  }

  // =========================================================================
  // Using it
  // =========================================================================

  /** A group opens or closes. A step shows what can be done with it. */
  choose(node: MapNode): void {
    this.selectedKey.set(node.key);
    if (node.children.length > 0) this.toggle(node);
  }

  onNodeKey(event: KeyboardEvent, node: MapNode): void {
    if (event.key !== 'Enter' && event.key !== ' ') return;
    event.preventDefault();
    this.choose(node);
  }

  toggle(node: MapNode): void {
    const opened = new Set(this.opened());
    if (!opened.delete(node.key)) {
      opened.add(node.key);
      // A step's record says its name and whether it is open to this person.
      this.records.read(
        node.children.filter(child => child.kind === 'step').map(child => child.contentId!)
      );
    }
    this.opened.set(opened);
  }

  setView(view: 'map' | 'list'): void {
    this.view.set(view);
  }

  /** Mint the universal EPR address for a content id (never a literal). */
  eprHref(id: string): string {
    return eprToUniversalHref({ id, tier: 'head' });
  }

  // =========================================================================
  // Moving the map
  // =========================================================================

  private startZoom(svg: SVGSVGElement, frame: HTMLElement): void {
    this.zoom = d3
      .zoom<SVGSVGElement, unknown>()
      .scaleExtent([0.3, 3])
      .on('zoom', (event: d3.D3ZoomEvent<SVGSVGElement, unknown>) => {
        this.transform.set(event.transform.toString());
      });
    d3.select(svg).call(this.zoom).on('dblclick.zoom', null);

    // Fits once there is a size to fit, and again whenever it changes.
    if (typeof ResizeObserver !== 'undefined') {
      this.resize = new ResizeObserver(() => this.fit());
      this.resize.observe(frame);
    }
  }

  zoomBy(factor: number): void {
    const svg = this.canvas()?.nativeElement;
    if (svg && this.zoom) d3.select(svg).call(this.zoom.scaleBy, factor);
  }

  /** Show the whole map, or as much as can be read, starting from the selected step. */
  fit(): void {
    const svg = this.canvas()?.nativeElement;
    const map = this.map();
    const { clientWidth: width, clientHeight: height } = this.frame()?.nativeElement ?? {};
    if (!svg || !map || !this.zoom || !width || !height) return;

    const scale = Math.max(SMALLEST_FIT, Math.min(1, width / map.width, height / map.height));
    const at = map.nodes.find(placed => placed.node.key === this.selectedKey()) ?? map.nodes[0];
    const along = (size: number, room: number, centre: number): number => {
      const drawn = size * scale;
      if (drawn <= room) return (room - drawn) / 2;
      return Math.min(0, Math.max(room - drawn, room / 2 - centre * scale));
    };
    d3.select(svg).call(
      this.zoom.transform,
      d3.zoomIdentity
        .translate(along(map.width, width, at.x), along(map.height, height, at.y))
        .scale(scale)
    );
  }
}

function stepsIn(nodes: MapNode[]): MapNode[] {
  return nodes.flatMap(node => (node.kind === 'step' ? [node] : stepsIn(node.children)));
}

/** The nodes from the root down to the step with this record, or none. */
function trailTo(node: MapNode, contentId: string): MapNode[] {
  if (node.contentId === contentId) return [node];
  for (const child of node.children) {
    const rest = trailTo(child, contentId);
    if (rest.length > 0) return [node, ...rest];
  }
  return [];
}
