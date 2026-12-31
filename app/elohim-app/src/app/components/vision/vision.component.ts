import { Component, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

import 'elohim-core/register';

import { EprRelationshipCardComponent } from '@app/elohim/components/epr-relationship-card/epr-relationship-card.component';

import type { EprRelationship } from '@app/elohim/models/epr-head.model';

@Component({
  selector: 'app-vision',
  imports: [EprRelationshipCardComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './vision.component.html',
})
export class VisionComponent {
  /** The six epic storylines, rendered as live self-resolving reference cards. */
  readonly epics: EprRelationship[] = [
    { type: 'EPIC', target: 'value-scanner-epic' },
    { type: 'EPIC', target: 'autonomous-entity-epic' },
    { type: 'EPIC', target: 'governance-epic' },
    { type: 'EPIC', target: 'social-medium-epic' },
    { type: 'EPIC', target: 'economic-coordination-epic' },
    { type: 'EPIC', target: 'public-observer-epic' },
  ];
}
