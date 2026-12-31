import { Component, computed, input } from '@angular/core';

// @coverage: 14.3% (2026-02-24)

import { type HumanProfile, getReachDescription } from '../../../../models/identity.model';

@Component({
  selector: 'app-profile-identity-section',
  standalone: true,
  templateUrl: './profile-identity-section.component.html',
  styleUrl: '../../../identity-page.css',
})
export class ProfileIdentitySectionComponent {
  readonly profile = input.required<HumanProfile>();

  readonly reach = computed(() => {
    const reach = this.profile().profileReach;
    return (reach && getReachDescription(reach)) || 'You have not chosen yet';
  });

  readonly joined = computed(() => {
    const date = new Date(this.profile().createdAt ?? '');
    return Number.isNaN(date.getTime())
      ? null
      : date.toLocaleDateString(undefined, { year: 'numeric', month: 'long', day: 'numeric' });
  });

  /** Interests are kept as tags, such as naming-things. */
  readable(affinity: string): string {
    return affinity.replaceAll('-', ' ');
  }
}
