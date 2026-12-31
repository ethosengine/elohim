import { Component, inject } from '@angular/core';

// @coverage: 88.0% (2026-02-24)

import { AnalyticsService } from '../../services/analytics.service';
import { CallToActionComponent } from '../call-to-action/call-to-action.component';
import { CrisisComponent } from '../crisis/crisis.component';
import { DesignPrinciplesComponent } from '../design-principles/design-principles.component';
import { ElohimHostComponent } from '../elohim-host/elohim-host.component';
import { FooterComponent } from '../footer/footer.component';
import { HeroComponent } from '../hero/hero.component';
import { LearningSuccessComponent } from '../learning-success/learning-success.component';
import { PathForwardComponent } from '../path-forward/path-forward.component';
import { VisionComponent } from '../vision/vision.component';

/**
 * The front page. Its sections are plain, always-present content: nothing waits for a
 * script, a scroll or an observer to be seen. The shared look of the sections is in
 * src/styles.css, scoped under app-home.
 */
@Component({
  selector: 'app-home',
  standalone: true,
  imports: [
    HeroComponent,
    CrisisComponent,
    VisionComponent,
    ElohimHostComponent,
    DesignPrinciplesComponent,
    LearningSuccessComponent,
    PathForwardComponent,
    CallToActionComponent,
    FooterComponent,
  ],
  templateUrl: './home.component.html',
})
export class HomeComponent {
  /** Creating the service is what starts it. */
  private readonly analytics = inject(AnalyticsService);
}
