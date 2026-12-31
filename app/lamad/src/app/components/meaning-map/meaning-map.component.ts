import { CommonModule } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  inject,
  Inject,
  OnInit,
  OnDestroy,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { RouterModule } from '@angular/router';

// @coverage: 100.0% (2026-02-24)

import { takeUntil, map } from 'rxjs/operators';

import { Subject, combineLatest } from 'rxjs';

import {
  LAMAD_AFFINITY_TRACKING,
  LAMAD_EPR_NAV,
  type ILamadAffinityTracking,
  type ILamadEprNav,
  type LamadCategoryAffinityStats,
} from '../../interfaces/cross-pillar.interface';
import { DataLoaderService } from '../../services/data-loader.service';

import { ContentNode } from '../../models';
import { getContentTypeIcon } from '../../utils/content-icons';

import type { IconName } from 'elohim-core/icons';

interface CategorySection {
  name: string;
  displayName: string;
  icon: string;
  nodes: ContentNodeWithAffinity[];
  stats: LamadCategoryAffinityStats | null;
  expanded: boolean;
}

type AffinityLevel = 'unseen' | 'low' | 'medium' | 'high';

interface ContentNodeWithAffinity extends ContentNode {
  affinity: number;
  affinityLevel: AffinityLevel;
}

@Component({
  selector: 'app-meaning-map',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule, RouterModule],
  templateUrl: './meaning-map.component.html',
  styleUrls: ['./meaning-map.component.css'],
  // OnPush-unsafe: ngOnInit subscribe mutation — see backlog-onpush-eager-debt-inventory
  changeDetection: ChangeDetectionStrategy.Eager,
})
export class MeaningMapComponent implements OnInit, OnDestroy {
  categories: CategorySection[] = [];
  isLoading = true;
  overallStats = {
    totalNodes: 0,
    averageAffinity: 0,
    engagedCount: 0,
  };

  private readonly destroy$ = new Subject<void>();
  private readonly eprNav: ILamadEprNav = inject(LAMAD_EPR_NAV);

  constructor(
    private readonly dataLoader: DataLoaderService,
    @Inject(LAMAD_AFFINITY_TRACKING)
    private readonly affinityService: ILamadAffinityTracking
  ) {}

  ngOnInit(): void {
    combineLatest([
      this.dataLoader
        .getContentIndex()
        .pipe(map(index => (index.nodes as unknown as ContentNode[]) ?? [])),
      this.affinityService.affinity$,
    ])
      .pipe(takeUntil(this.destroy$))
      .subscribe(([nodes, _affinity]) => {
        if (nodes.length > 0) {
          this.buildMeaningMap(nodes);
          this.isLoading = false;
        }
      });
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  /**
   * Build the hierarchical Meaning Map from content nodes
   */
  private buildMeaningMap(contentNodes: ContentNode[]): void {
    // Get affinity stats
    const stats = this.affinityService.getStats(contentNodes);
    this.overallStats = {
      totalNodes: stats.totalNodes,
      averageAffinity: stats.averageAffinity,
      engagedCount: stats.engagedNodes,
    };

    // Group nodes by category
    const categoryMap = new Map<string, ContentNode[]>();
    contentNodes.forEach(node => {
      const category = node.metadata?.['category'] ?? 'uncategorized';
      if (!categoryMap.has(category)) {
        categoryMap.set(category, []);
      }
      categoryMap.get(category)!.push(node);
    });

    // Build category sections
    this.categories = Array.from(categoryMap.entries()).map(([categoryName, nodes]) => {
      const nodesWithAffinity = nodes.map(node => this.enrichNodeWithAffinity(node));

      // Sort by affinity (lower affinity first to encourage exploration)
      nodesWithAffinity.sort((a, b) => a.affinity - b.affinity);

      return {
        name: categoryName,
        displayName: this.getCategoryDisplayName(categoryName),
        icon: this.getCategoryIcon(categoryName),
        nodes: nodesWithAffinity,
        stats: stats.byCategory.get(categoryName) ?? null,
        expanded: true, // Default to expanded
      };
    });

    // Sort categories by average affinity (lowest first)
    this.categories.sort((a, b) => {
      const aAvg = a.stats?.averageAffinity ?? 0;
      const bAvg = b.stats?.averageAffinity ?? 0;
      return aAvg - bAvg;
    });
  }

  /**
   * Enrich a content node with affinity data
   */
  private enrichNodeWithAffinity(node: ContentNode): ContentNodeWithAffinity {
    const affinity = this.affinityService.getAffinity(node.id);
    return {
      ...node,
      affinity,
      affinityLevel: this.getAffinityLevel(affinity),
    };
  }

  /**
   * Get affinity level category
   */
  getAffinityLevel(affinity: number): 'unseen' | 'low' | 'medium' | 'high' {
    if (affinity === 0) return 'unseen';
    if (affinity <= 0.33) return 'low';
    if (affinity <= 0.66) return 'medium';
    return 'high';
  }

  /**
   * Get user-friendly category display name
   */
  private getCategoryDisplayName(category: string): string {
    const displayNames: Record<string, string> = {
      core: 'Core Platform',
      'value-scanner': 'Value Scanner',
      deployment: 'Deployment & CI/CD',
      uncategorized: 'Other',
    };
    return displayNames[category] ?? category;
  }

  /**
   * Get icon for category
   */
  private getCategoryIcon(category: string): string {
    const icons: Record<string, string> = {
      core: 'governance',
      'value-scanner': 'diamond',
      deployment: 'rocket_launch',
      uncategorized: 'description',
    };
    return icons[category] ?? 'folder';
  }

  /**
   * Toggle category expansion
   */
  toggleCategory(category: CategorySection): void {
    category.expanded = !category.expanded;
  }

  /**
   * Navigate to content viewer
   */
  viewContent(node: ContentNodeWithAffinity): void {
    this.eprNav.navigate(`/epr/${encodeURIComponent(node.id)}`); // route-literal-ok: sanctioned EprNavService universal /epr/{id} nav (cross-bundle resource viewer), not a raw literal mint
  }

  /**
   * Get affinity color class
   */
  getAffinityColorClass(level: 'unseen' | 'low' | 'medium' | 'high'): string {
    const classes: Record<string, string> = {
      unseen: 'affinity-unseen',
      low: 'affinity-low',
      medium: 'affinity-medium',
      high: 'affinity-high',
    };
    return classes[level];
  }

  /**
   * Get affinity percentage for progress bar
   */
  getAffinityPercentage(affinity: number): number {
    return Math.round(affinity * 100);
  }

  /**
   * Get content type display name
   */
  getContentTypeDisplay(contentType: string): string {
    const displays: Record<string, string> = {
      epic: 'Epic',
      feature: 'Feature',
      scenario: 'Scenario',
    };
    return displays[contentType] ?? contentType;
  }

  /**
   * Get content type icon
   */
  getContentTypeIcon(contentType: string): IconName {
    return getContentTypeIcon(contentType);
  }
}
