import { Component, inject } from '@angular/core';
import { Router } from '@angular/router';

@Component({
  selector: 'app-lost-key-entry',
  standalone: true,
  templateUrl: './lost-key-entry.component.html',
  styleUrl: '../../../../imagodei/components/identity-page.css',
})
export class LostKeyEntryComponent {
  private readonly router = inject(Router);

  goRecovery(): void {
    void this.router.navigate(['/identity/recover']);
  }
}
