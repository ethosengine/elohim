import { Location } from '@angular/common';
import { Component, CUSTOM_ELEMENTS_SCHEMA, OnInit, inject } from '@angular/core';
import { Router, RouterLink } from '@angular/router';

// @coverage: 100.0% (2026-02-24)

import { SeoService } from '../../shared/services/seo.service';

/** An address in Lamad with nothing at it: say so, and offer the ways on. */
@Component({
  selector: 'app-lamad-not-found',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink],
  templateUrl: './lamad-not-found.component.html',
  styleUrl: './lamad-not-found.component.css',
})
export class LamadNotFoundComponent implements OnInit {
  private readonly seoService = inject(SeoService);
  private readonly router = inject(Router);
  private readonly location = inject(Location);

  /**
   * True only when this tab has a page of ours behind it. Someone who opened a bad link in
   * a new tab has nowhere to go back to.
   */
  readonly cameFromHere = !!this.router.currentNavigation()?.previousNavigation;

  ngOnInit(): void {
    this.seoService.updateSeo({
      title: 'Lamad: Page not found',
      description: 'There is nothing at this address in Lamad.',
      noIndex: true,
      openGraph: {
        ogType: 'website',
      },
    });
  }

  goBack(): void {
    this.location.back();
  }
}
