import { HttpClient } from '@angular/common/http';
import { Component, CUSTOM_ELEMENTS_SCHEMA, computed, inject, signal } from '@angular/core';

// @coverage: 100.0% (2026-02-24)

import 'elohim-core/register';

import { environment } from '../../../environments/environment';

export interface BuildInfo {
  commit: string;
  version: string;
  buildTime: string;
  environment: string;
  service: string;
}

@Component({
  selector: 'app-footer',
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './footer.component.html',
  styleUrl: './footer.component.css',
})
export class FooterComponent {
  private readonly http = inject(HttpClient);

  readonly lamadHref = '/lamad'; // route-literal-ok: sanctioned cross-bundle mount link (elohim-app gospel), not a minted content link
  gitHash = environment.gitHash;
  githubCommitUrl = `https://github.com/ethosengine/elohim/commit/${environment.gitHash}`;
  buildInfo = signal<BuildInfo | null>(null);
  /** What the server says it serves, else what this build was compiled from. */
  readonly commit = computed(() => this.buildInfo()?.commit ?? this.gitHash);

  constructor() {
    if (environment.gitHash !== 'local-dev') {
      this.http.get<BuildInfo>('/version.json').subscribe({
        next: info => {
          this.buildInfo.set(info);
          this.githubCommitUrl = `https://github.com/ethosengine/elohim/commit/${info.commit}`;
        },
        error: () => {
          // Silently fall back to environment.gitHash display
        },
      });
    }
  }
}
