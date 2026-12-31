import { CommonModule } from '@angular/common';
import {
  Component,
  Input,
  Output,
  EventEmitter,
  OnChanges,
  OnDestroy,
  SimpleChanges,
  ElementRef,
  ViewChild,
  AfterViewInit,
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  inject,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';

// @coverage: 43.4% (2026-02-24)

import { takeUntil } from 'rxjs/operators';

import * as d3 from 'd3';
import { Subject } from 'rxjs';

import {
  MiniGraphData,
  MiniGraphNode,
  RelationshipType,
} from '../../models/exploration-context.model';
import { RelatedConceptsService } from '../../services/related-concepts.service';

/**
 * D3 node interface extending MiniGraphNode with simulation properties.
 */
interface D3Node extends MiniGraphNode, d3.SimulationNodeDatum {
  x?: number;
  y?: number;
  fx?: number | null;
  fy?: number | null;
}

/**
 * D3 link interface for simulation.
 */
interface D3Link extends d3.SimulationLinkDatum<D3Node> {
  source: string | D3Node;
  target: string | D3Node;
  relationshipType: RelationshipType;
}

/** More neighbours than this and their names would print over one another. */
const MAX_NAMED_NEIGHBOURS = 5;

/** Room kept between a mark and the edge of the map. */
const EDGE_ROOM = 16;

/**
 * MiniGraphComponent - Compact D3.js neighborhood visualization.
 *
 * Shows immediate neighborhood of a concept in a small, interactive graph.
 * Optimized for embedding in sidebars and panels.
 *
 * Features:
 * - Simplified force-directed layout
 * - Focus node highlighted in center
 * - Relationship type indicated by edge style
 * - Click to navigate, double-click to explore in full graph
 *
 * Usage:
 * ```html
 * <app-mini-graph
 *   [focusNodeId]="conceptId"
 *   [depth]="1"
 *   [height]="200"
 *   (nodeSelected)="onConceptClick($event)"
 *   (exploreRequested)="openFullGraph()">
 * </app-mini-graph>
 * ```
 */
@Component({
  selector: 'app-mini-graph',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="mini-graph-container" [style.height.px]="isEmpty ? null : height">
      @if (isLoading) {
        <div class="loading-overlay">
          <span class="loading-spinner" role="status" aria-label="Loading the map"></span>
        </div>
      }

      @if (isEmpty && !isLoading) {
        <div class="empty-state">
          <span>
            {{ failed ? "We couldn't load the map." : 'Nothing is linked to this yet.' }}
          </span>
        </div>
      }

      <div #graphContainer class="graph-viewport" [hidden]="isEmpty"></div>

      @if (hoveredNode && !hoveredNode.isFocus) {
        <div class="node-tooltip" [style.left.px]="tooltipX" [style.top.px]="tooltipY">
          <span class="tooltip-title">{{ hoveredNode.title }}</span>
        </div>
      }

      @if (!isEmpty) {
        <button
          type="button"
          class="expand-button"
          (click)="onExpandClick()"
          aria-label="Open in the full graph"
        >
          <elohim-icon name="open_in_full"></elohim-icon>
        </button>
      }
    </div>
  `,
  styles: [
    `
      .mini-graph-container {
        position: relative;
        width: 100%;
        background: var(--el-surface-2);
        border-radius: var(--el-radius-md);
        overflow: hidden;
      }

      .graph-viewport {
        width: 100%;
        height: 100%;
      }

      .empty-state {
        padding: var(--el-space-md);
        text-align: center;
      }

      .loading-overlay {
        position: absolute;
        inset: 0;
        display: flex;
        align-items: center;
        justify-content: center;
        background: var(--el-surface-2);
      }

      .loading-spinner {
        width: 1.5rem;
        height: 1.5rem;
        border: 2px solid var(--el-border);
        border-top-color: var(--el-action);
        border-radius: 50%;
        animation: spin 0.8s linear infinite;
      }

      @keyframes spin {
        to {
          transform: rotate(360deg);
        }
      }

      .empty-state {
        color: var(--el-text-muted);
        font-size: 0.875rem;
      }

      .node-tooltip {
        position: absolute;
        padding: 0.375rem 0.625rem;
        background: var(--el-surface);
        border: 1px solid var(--el-border);
        border-radius: var(--el-radius-sm);
        box-shadow: var(--el-shadow-soft);
        pointer-events: none;
        z-index: 10;
        display: flex;
        flex-direction: column;
        gap: 0.125rem;
        transform: translate(-50%, -100%);
        margin-top: -8px;
      }

      .tooltip-title {
        font-weight: 500;
        font-size: 0.8125rem;
        color: var(--el-text-strong);
        white-space: nowrap;
        max-width: 150px;
        overflow: hidden;
        text-overflow: ellipsis;
      }

      .expand-button {
        position: absolute;
        bottom: 0.25rem;
        right: 0.25rem;
        width: 2.75rem;
        height: 2.75rem;
        display: flex;
        align-items: center;
        justify-content: center;
        background: var(--el-surface);
        border: 1px solid var(--el-border);
        border-radius: var(--el-radius-md);
        cursor: pointer;
        font-size: 1rem;
        color: var(--el-text);
        transition: all 0.15s ease;
      }

      .expand-button:hover {
        background: var(--el-action-hover);
        color: var(--el-on-action);
        border-color: var(--el-action);
      }

      /* SVG Styles (applied via D3) */
      :host ::ng-deep .mini-graph-svg {
        display: block;
      }

      :host ::ng-deep .node-circle {
        cursor: pointer;
        transition: all 0.15s ease;
      }

      :host ::ng-deep .node-circle:hover {
        stroke-width: 3px;
      }

      :host ::ng-deep .node-circle:focus-visible {
        outline: 2px solid var(--el-focus-ring);
        outline-offset: 2px;
      }

      :host ::ng-deep .node-circle.focus {
        fill: var(--el-action);
        stroke: var(--el-action-hover);
        stroke-width: 3px;
      }

      :host ::ng-deep .node-circle.neighbor {
        fill: var(--el-surface-3);
        stroke: var(--el-action);
      }

      :host ::ng-deep .edge-line {
        stroke: var(--el-border-strong);
        stroke-width: 1.5px;
        fill: none;
      }

      :host ::ng-deep .edge-line.prerequisite {
        stroke: var(--el-caution);
        stroke-dasharray: 4, 2;
      }

      :host ::ng-deep .edge-line.extension {
        stroke: var(--el-success);
      }

      :host ::ng-deep .edge-line.related {
        stroke: var(--el-info);
        stroke-dasharray: 2, 2;
      }

      :host ::ng-deep .edge-line.contains {
        stroke: var(--el-text-muted);
      }

      :host ::ng-deep .node-label {
        font-size: 11px;
        fill: var(--el-text-strong);
        text-anchor: middle;
        pointer-events: none;
        user-select: none;
      }
    `,
  ],
})
export class MiniGraphComponent implements OnChanges, OnDestroy, AfterViewInit {
  /** Focus node ID (center of the graph) */
  @Input({ required: true }) focusNodeId!: string;

  /** Traversal depth from focus */
  @Input() depth = 1;

  /** Maximum nodes to display */
  @Input() maxNodes = 15;

  /** Container height in pixels */
  @Input() height = 200;

  /** Emitted when a node is clicked */
  @Output() nodeSelected = new EventEmitter<string>();

  /** Emitted when expand button is clicked */
  @Output() exploreRequested = new EventEmitter<void>();

  @ViewChild('graphContainer', { static: true }) graphContainer!: ElementRef<HTMLDivElement>;

  isLoading = true;
  isEmpty = false;
  /** The map is blank because it could not be read, not because nothing is linked. */
  failed = false;
  hoveredNode: MiniGraphNode | null = null;
  tooltipX = 0;
  tooltipY = 0;

  private graphData: MiniGraphData | null = null;
  private svg: d3.Selection<SVGSVGElement, unknown, null, undefined> | null = null;
  private simulation: d3.Simulation<D3Node, D3Link> | null = null;
  private width = 300;
  private readonly destroy$ = new Subject<void>();

  private readonly relatedConceptsService = inject(RelatedConceptsService);
  private readonly cdr = inject(ChangeDetectorRef);

  ngAfterViewInit(): void {
    this.initializeSvg();
    // A neighbourhood read before can arrive before there is anything to draw it on.
    this.renderGraph();
  }

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['focusNodeId'] && this.focusNodeId) {
      this.loadNeighborhood();
    }
    if (changes['height'] && this.svg) {
      this.updateDimensions();
    }
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
    this.stopSimulation();
  }

  /**
   * Handle expand button click.
   */
  onExpandClick(): void {
    this.exploreRequested.emit();
  }

  /**
   * Initialize the SVG canvas.
   */
  private initializeSvg(): void {
    const container = this.graphContainer.nativeElement;
    this.width = container.clientWidth || 300;

    // Clear existing
    d3.select(container).selectAll('*').remove();

    // Create SVG
    this.svg = d3
      .select(container)
      .append('svg')
      .attr('class', 'mini-graph-svg')
      .attr('role', 'group')
      .attr('aria-label', 'Concept map')
      .attr('width', '100%')
      .attr('height', '100%')
      .attr('viewBox', `${-this.width / 2} ${-this.height / 2} ${this.width} ${this.height}`);

    // Add groups for edges and nodes (edges first so nodes are on top)
    this.svg.append('g').attr('class', 'edges-group');
    this.svg.append('g').attr('class', 'nodes-group');
  }

  /**
   * Update dimensions when height changes.
   */
  private updateDimensions(): void {
    if (!this.svg) return;
    this.svg.attr('viewBox', `${-this.width / 2} ${-this.height / 2} ${this.width} ${this.height}`);
    this.renderGraph();
  }

  /**
   * Load neighborhood data.
   */
  private loadNeighborhood(): void {
    this.isLoading = true;
    this.isEmpty = false;
    this.failed = false;
    this.cdr.markForCheck();

    this.relatedConceptsService
      .getNeighborhood(this.focusNodeId, {
        depth: this.depth,
        maxNodes: this.maxNodes,
      })
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: data => {
          this.graphData = data;
          this.isEmpty = data.neighbors.length === 0;
          this.isLoading = false;
          this.cdr.markForCheck();
          this.renderGraph();
        },
        error: _err => {
          this.isLoading = false;
          this.isEmpty = true;
          this.failed = true;
          this.cdr.markForCheck();
        },
      });
  }

  /**
   * Render the graph visualization.
   */
  private renderGraph(): void {
    if (!this.svg || !this.graphData || this.isEmpty) return;

    // Stop existing simulation
    this.stopSimulation();

    // Prepare nodes
    const nodes: D3Node[] = [{ ...this.graphData.focus }, ...this.graphData.neighbors];

    const named = this.graphData.neighbors.length <= MAX_NAMED_NEIGHBOURS;

    // Prepare links (convert string IDs to node references)
    const links: D3Link[] = this.graphData.edges.map(edge => ({
      source: edge.source,
      target: edge.target,
      relationshipType: edge.relationshipType,
    }));

    // Create simulation
    this.simulation = d3
      .forceSimulation<D3Node, D3Link>(nodes)
      .force(
        'link',
        d3
          .forceLink<D3Node, D3Link>(links)
          .id(d => d.id)
          .distance(60)
      )
      .force('charge', d3.forceManyBody().strength(-150))
      .force('center', d3.forceCenter(0, 0))
      .force('collision', d3.forceCollide().radius(named ? 32 : 16));

    // Pin focus node to center
    const focusNode = nodes.find(n => n.isFocus);
    if (focusNode) {
      focusNode.fx = 0;
      focusNode.fy = 0;
    }

    // Render edges
    const edgesGroup = this.svg.select<SVGGElement>('g.edges-group');
    edgesGroup.selectAll('*').remove();

    const edgeSelection = edgesGroup
      .selectAll<SVGLineElement, D3Link>('line')
      .data(links)
      .enter()
      .append('line')
      .attr('class', d => `edge-line ${this.getEdgeClass(d.relationshipType)}`);

    // Render nodes
    const nodesGroup = this.svg.select<SVGGElement>('g.nodes-group');
    nodesGroup.selectAll('*').remove();

    const nodeSelection = nodesGroup
      .selectAll<SVGCircleElement, D3Node>('circle')
      .data(nodes)
      .enter()
      .append('circle')
      .attr('class', d => `node-circle ${d.isFocus ? 'focus' : 'neighbor'}`)
      .attr('r', d => (d.isFocus ? 14 : 10))
      .attr('tabindex', d => (d.isFocus ? null : 0))
      .attr('role', d => (d.isFocus ? 'img' : 'link'))
      .attr('aria-label', d => (d.isFocus ? `${d.title}, this lesson` : d.title))
      .on('keydown', (event: KeyboardEvent, d) => {
        if (!d.isFocus && (event.key === 'Enter' || event.key === ' ')) {
          event.preventDefault();
          this.nodeSelected.emit(d.id);
        }
      })
      .on('click', (_event, d) => {
        if (!d.isFocus) {
          this.nodeSelected.emit(d.id);
        }
      })
      .on('mouseenter focus', (_event, d) => {
        this.hoveredNode = d;
        this.tooltipX = this.width / 2 + (d.x ?? 0);
        this.tooltipY = this.height / 2 + (d.y ?? 0);
        this.cdr.markForCheck();
      })
      .on('mouseleave blur', () => {
        this.hoveredNode = null;
        this.cdr.markForCheck();
      });

    nodesGroup
      .selectAll<SVGTextElement, D3Node>('text')
      .data(named ? nodes.filter(n => !n.isFocus) : [])
      .enter()
      .append('text')
      .attr('class', 'node-label')
      .attr('dy', 22)
      .attr('aria-hidden', 'true')
      .text(d => this.truncateLabel(d.title, 16));

    // Update positions on tick
    const across = this.width / 2 - EDGE_ROOM;
    const down = this.height / 2 - EDGE_ROOM;
    this.simulation.on('tick', () => {
      for (const node of nodes) {
        node.x = Math.max(-across, Math.min(across, node.x ?? 0));
        node.y = Math.max(-down, Math.min(down, node.y ?? 0));
      }
      edgeSelection
        .attr('x1', d => (d.source as D3Node).x ?? 0)
        .attr('y1', d => (d.source as D3Node).y ?? 0)
        .attr('x2', d => (d.target as D3Node).x ?? 0)
        .attr('y2', d => (d.target as D3Node).y ?? 0);

      nodeSelection.attr('cx', d => d.x ?? 0).attr('cy', d => d.y ?? 0);

      nodesGroup
        .selectAll<SVGTextElement, D3Node>('text')
        .attr('x', d => d.x ?? 0)
        .attr('y', d => d.y ?? 0);
    });

    // Run simulation for a short time then stop
    this.simulation.alpha(1).restart();
    setTimeout(() => {
      this.simulation?.alpha(0);
    }, 1500);
  }

  /**
   * Stop the D3 simulation.
   */
  private stopSimulation(): void {
    if (this.simulation) {
      this.simulation.stop();
      this.simulation = null;
    }
  }

  /**
   * Get CSS class for edge based on relationship type.
   */
  private getEdgeClass(type: RelationshipType): string {
    const classMap: Record<string, string> = {
      PREREQUISITE: 'prerequisite',
      FOUNDATION: 'prerequisite',
      DEPENDS_ON: 'prerequisite',
      EXTENDS: 'extension',
      RELATES_TO: 'related',
      CONTAINS: 'contains',
    };
    return classMap[type] || '';
  }

  /**
   * Truncate label to max length.
   */
  private truncateLabel(text: string, maxLength: number): string {
    if (text.length <= maxLength) return text;
    return text.substring(0, maxLength - 1) + '…';
  }
}
