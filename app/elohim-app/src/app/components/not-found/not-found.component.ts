import { Location } from '@angular/common';
import { Component, CUSTOM_ELEMENTS_SCHEMA, OnInit, inject } from '@angular/core';
import { Router, RouterLink } from '@angular/router';

import 'elohim-core/register';
import { ELOHIM_SEARCH_ROUTE } from 'elohim-core';

// @coverage: 100.0% (2026-02-24)

import { SeoService } from '../../services/seo.service';

/** An address with nothing at it: say so, show the address, and offer the ways on. */
@Component({
  selector: 'app-not-found',
  standalone: true,
  imports: [RouterLink],
  templateUrl: './not-found.component.html',
  styleUrl: './not-found.component.css',
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
})
export class NotFoundComponent implements OnInit {
  private readonly seoService = inject(SeoService);
  private readonly router = inject(Router);
  private readonly location = inject(Location);

  attemptedUrl = '';

  /**
   * True only when this tab has a page of ours behind it. Someone who opened a bad link in
   * a new tab has nowhere to go back to, and going back would do nothing or leave the site.
   */
  readonly cameFromHere = !!this.router.currentNavigation()?.previousNavigation;

  /** Fixed places in the lamad bundle, so plain links rather than router links. */
  readonly lamadLinks = {
    home: '/lamad', // route-literal-ok: cross-bundle mount link, not a minted content link
    search: ELOHIM_SEARCH_ROUTE,
  };

  ngOnInit(): void {
    this.attemptedUrl = this.router.url;

    this.seoService.updateSeo({
      title: 'Page not found',
      description: 'The page you are looking for could not be found.',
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
