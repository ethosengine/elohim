import { Injectable } from '@angular/core';

// @coverage: 100.0% (2026-02-24)

import { Observable, of } from 'rxjs';

import { environment } from '../../environments/environment';

export interface AppConfig {
  readonly logLevel: 'debug' | 'info' | 'warn' | 'error';
  readonly environment: string;
  /** CI-substituted git commit hash (ServingContext.buildId source). */
  readonly gitHash: string;
}

/**
 * The build's own settings. Each build compiles its `environment.<name>.ts`, so
 * the answer is already in the page and nothing is requested for it.
 */
@Injectable({
  providedIn: 'root',
})
export class ConfigService {
  readonly config$: Observable<AppConfig> = of({
    logLevel: environment.logLevel || (environment.production ? 'error' : 'debug'),
    environment: environment.environment || (environment.production ? 'production' : 'development'),
    gitHash: environment.gitHash,
  });

  getConfig(): Observable<AppConfig> {
    return this.config$;
  }
}
