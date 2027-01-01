import { Component, computed, inject } from '@angular/core';

import { Read, type ReadOptions } from '../../../core/read/read';
import type { PipelineResponse } from '../../../models/doorway.model';
import { DoorwayAdminService } from '../../../services/doorway-admin.service';
import { FigureComponent, figureText, percentText } from '../../shared/figure.component';
import { ReadNoticeComponent } from '../../shared/read-notice.component';
import type { DashboardTab } from './dashboard-tab';

/**
 * How many accounts are at each stage, as a share of every account ever registered. Never a
 * rate from one stage to the next: these are counts of now, and they overlap.
 */
export function pipelineStages(p: PipelineResponse) {
  return [
    { key: 'active', label: 'Can sign in', count: p.registeredActive },
    { key: 'hosted', label: 'Were given a place here', count: p.hostedTotal },
    { key: 'graduating', label: 'Have taken their key', count: p.graduatingCount },
    { key: 'steward', label: 'Run their own node', count: p.stewardCount },
  ].map(stage => ({
    ...stage,
    share: p.registeredTotal > 0 ? stage.count / p.registeredTotal : 0,
  }));
}

/** How many people are at each stage from an account here to their own node. */
@Component({
  selector: 'app-pipeline-tab',
  imports: [FigureComponent, ReadNoticeComponent],
  template: `
    <h2>Accounts by stage</h2>
    <p class="lead">
      From an account here to a node of one's own. One account can be counted at more than one
      stage. Every stage but the first still counts closed accounts, even after their place is
      removed, so not all of these places are still in use. The Overview counts the people with a
      current hosting promise.
    </p>
    <app-read-notice
      [read]="pipeline"
      what="the accounts by stage"
      retryTestid="pipeline-retry"
      [empty]="pipeline.value()?.registeredTotal === 0"
      emptyText="Nobody has registered here yet."
    />
    @if (pipeline.value(); as p) {
      @if (p.registeredTotal > 0) {
        <app-figure
          class="total"
          label="Accounts ever registered"
          [value]="p.registeredTotal"
          note="closed accounts are included"
        />
        <ul class="stages">
          @for (stage of stages(); track stage.key) {
            <li class="stage">
              <span>{{ stage.label }}</span>
              <span class="count">
                {{ figureText(stage.count) }}
                <span class="share">({{ percentText(stage.share) }})</span>
              </span>
              <div class="track">
                @if (stage.count > 0) {
                  <div class="bar" [style.width.%]="stage.share * 100"></div>
                }
              </div>
            </li>
          }
        </ul>
      }
    }
  `,
  styleUrls: ['./tab-blocks.css', './pipeline-tab.component.css'],
})
export class PipelineTabComponent implements DashboardTab {
  private readonly admin = inject(DoorwayAdminService);

  readonly pipeline = new Read<PipelineResponse>(() => this.admin.getPipeline());

  readonly stages = computed(() => {
    const pipeline = this.pipeline.value();
    return pipeline ? pipelineStages(pipeline) : [];
  });

  protected readonly figureText = figureText;
  protected readonly percentText = percentText;

  refresh(options?: ReadOptions): Promise<boolean> {
    return this.pipeline.load(options);
  }
}
