import { bootstrapApplication } from '@angular/platform-browser';
import { getThemeStore } from 'elohim-core/theme';
// Side effect: defines <elohim-icon>, the one shared element these pages draw themselves.
// 'elohim-core/register' defines all of them, and would more than double what a first visit loads.
import 'elohim-core/register-icon';

import { appConfig } from './app/app.config';
import { AppComponent } from './app/app.component';

// From the start, so that a choice made in another tab reaches pages with no theme button.
getThemeStore();

bootstrapApplication(AppComponent, appConfig).catch((error: unknown) => {
  console.error('The doorway pages could not start:', error);
  const notice = document.createElement('p');
  notice.setAttribute('role', 'alert');
  notice.textContent = "We couldn't open this page. Reload it to try again.";
  document.body.append(notice);
});
