/**
 * Asks a person before something changes another person's account or the network.
 *
 *   const yes = await confirmDialog.confirm({
 *     title: 'Remove elohim.host?',
 *     text: 'This doorway stops looking it up. You can add it again.',
 *     action: 'Remove',
 *   });
 */

import { ApplicationRef, Injectable, createComponent, inject } from '@angular/core';
import { NavigationStart, Router } from '@angular/router';
import { filter, take } from 'rxjs';

import {
  ConfirmDialogComponent,
  type ConfirmQuestion,
} from '../../components/shared/confirm-dialog.component';

export type { ConfirmQuestion };

@Injectable({ providedIn: 'root' })
export class ConfirmDialogService {
  private readonly app = inject(ApplicationRef);
  private readonly router = inject(Router);

  /**
   * True when the person agreed. Escape, Cancel and closing it any other way are false. So is
   * leaving the page: the question was about what stood there.
   */
  confirm(question: ConfirmQuestion): Promise<boolean> {
    const ref = createComponent(ConfirmDialogComponent, { environmentInjector: this.app.injector });
    ref.setInput('question', question);
    this.app.attachView(ref.hostView);
    document.body.append(ref.location.nativeElement as HTMLElement);
    ref.changeDetectorRef.detectChanges();

    return new Promise(resolve => {
      const finish = (yes: boolean): void => {
        leaving.unsubscribe();
        ref.destroy();
        resolve(yes);
      };
      const leaving = this.router.events
        .pipe(
          filter(event => event instanceof NavigationStart),
          take(1)
        )
        .subscribe(() => finish(false));
      ref.instance.answered.subscribe(finish);
      ref.instance.open();
    });
  }
}
