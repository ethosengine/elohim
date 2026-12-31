/**
 * CommunityInterventionComponent: what a community may do together about a
 * pattern of harm.
 *
 * No server takes, holds or answers an intervention yet, so this page has no
 * form: a person who believes they have asked for help, and has not, is worse
 * off than one who is told so. When it is built, the rules are in
 * `models/stewardship.model.ts` (weights, threshold, categories) and the form
 * belongs here.
 *
 * "The goal is a world where Jerry can flourish too, just not at others'
 * expense."
 */

import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component } from '@angular/core';
import { RouterLink } from '@angular/router';

@Component({
  selector: 'app-community-intervention',
  standalone: true,
  imports: [RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './community-intervention.component.html',
  styleUrl: '../identity-page.css',
})
export class CommunityInterventionComponent {}
