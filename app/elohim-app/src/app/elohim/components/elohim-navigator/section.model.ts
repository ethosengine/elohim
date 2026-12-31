/** One page in a place's own navigation, below the top bar. */
export interface PageSection {
  label: string;
  route: string;
  /** Match the address exactly: set it on the place's own first page. */
  exact?: boolean;
  /** An <elohim-icon> name, drawn in a column. */
  icon?: string;
  /** Starts a new group with this name. Shown in a column on a wide screen. */
  group?: string;
  /** The page is there but does nothing yet; the link says so before the click. */
  planned?: boolean;
  testid?: string;
}

const PLANNED_GROUP = 'Not built yet';

/** The same pages with the unbuilt ones moved to the end, in a group that says so. */
export function plannedLast(sections: readonly PageSection[]): readonly PageSection[] {
  let group: string | undefined;
  const named = sections.map(section => {
    group = section.group ?? group;
    return { ...section, group: section.planned ? PLANNED_GROUP : group };
  });
  const ordered = [...named.filter(s => !s.planned), ...named.filter(s => s.planned)];
  return ordered.map((section, i) =>
    section.group === ordered[i - 1]?.group ? { ...section, group: undefined } : section
  );
}
