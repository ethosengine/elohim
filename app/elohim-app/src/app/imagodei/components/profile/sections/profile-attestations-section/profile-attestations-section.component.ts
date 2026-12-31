import 'elohim-core/register';

import { Component, input, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

// @coverage: 50.0% (2026-02-24)

@Component({
  selector: 'app-profile-attestations-section',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './profile-attestations-section.component.html',
  styleUrl: '../../../identity-page.css',
})
export class ProfileAttestationsSectionComponent {
  readonly attestations = input.required<string[]>();

  /** An attestation arrives as its kind, such as path-complete. */
  readable(attestation: string): string {
    const words = attestation.replaceAll(/[-_]+/g, ' ').trim();
    return words.charAt(0).toUpperCase() + words.slice(1);
  }
}
