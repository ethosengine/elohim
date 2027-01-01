import { Injectable } from '@angular/core';

import { ElohimTheme, getThemeStore } from 'elohim-core/theme';
import { BehaviorSubject, Observable } from 'rxjs';

export type Theme = ElohimTheme;

/**
 * Light, dark, or as the device asks: the choice every page of this origin shares.
 *
 * elohim-core's ThemeStore holds it, writes it to `<html data-theme>`, where the graphos
 * tokens read it, and hears it change in another tab or another bundle. This service only
 * lets Angular watch. index.html applies the saved choice before the first paint.
 */
@Injectable({
  providedIn: 'root',
})
export class ThemeService {
  private readonly store = getThemeStore();
  private readonly currentTheme$ = new BehaviorSubject<Theme>(this.store.theme);

  constructor() {
    this.store.subscribe(theme => this.currentTheme$.next(theme));
  }

  getTheme(): Observable<Theme> {
    return this.currentTheme$.asObservable();
  }

  getCurrentTheme(): Theme {
    return this.currentTheme$.value;
  }

  cycleTheme(): void {
    this.store.cycle();
  }

  setTheme(theme: Theme): void {
    this.store.set(theme);
  }
}
