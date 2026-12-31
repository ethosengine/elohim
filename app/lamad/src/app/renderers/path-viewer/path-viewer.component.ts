import {
  ChangeDetectionStrategy,
  Component,
  Input,
  OnChanges,
  SimpleChanges,
  inject,
} from '@angular/core';

import { eprToUniversalHref, parseEpr } from '@elohim/service';

import type { EprCompositeBody, Item, Section } from '../../generated/body-types';
import { OutlineStep, stepName } from '../../components/path-navigator/path-outline';
import { StepRecordsService } from '../../components/path-navigator/step-records.service';
import { ContentNode } from '../../models/content-node.model';

/** One step, with the universal address (/epr/{id}) minted from its ref. */
interface OutlineItem {
  ref: string;
  step: OutlineStep;
  lessonTitle?: string;
  narrative?: string;
  href: string;
}

/** A titled run of steps inside a section, or the section's own steps when `title` is empty. */
interface OutlineLesson {
  id: string;
  title?: string;
  description?: string;
  items: OutlineItem[];
}

interface OutlineSection {
  id: string;
  title?: string;
  description?: string;
  estimatedDuration?: string;
  lessons: OutlineLesson[];
}

/**
 * PathViewerComponent — renders a `contentFormat: 'epr-composite'` node AS the
 * focal lens of an EPR atom: a clean, accessible OUTLINE of the path.
 *
 * This is NOT the full path player (progress / mastery / step navigation) —
 * that lives at the pillar mount (lamad/path/:id). Here the composite is
 * shown as an atom would be seen at its universal address: a legible table of
 * contents whose items link to their own universal addresses.
 *
 * Body shape comes from the lamad manifest's `epr-composite-body` schema
 * (generated `EprCompositeBody`). `node.content` arrives as a JSON string; we
 * parse it tolerantly and fall back to a graceful "no steps yet" note on
 * empty / absent / malformed bodies — never a crash, never a raw JSON dump.
 *
 * Item links are minted via `eprToUniversalHref(parseEpr(ref))` — `parseEpr`
 * normalizes both `epr:concept-id` and bare `concept-id` refs to a head-tier
 * EprRef, yielding the universal address. Route literals are forbidden here
 * (the bundle route-literal linter enforces the minter).
 */
@Component({
  selector: 'app-path-viewer',
  standalone: true,
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './path-viewer.component.html',
  styleUrls: ['./path-viewer.component.css'],
})
export class PathViewerComponent implements OnChanges {
  @Input() node!: ContentNode;

  private readonly records = inject(StepRecordsService);

  /** Parsed, display-ready sections. Empty when the body is absent/invalid. */
  sections: OutlineSection[] = [];

  /** True when there is nothing to render (graceful empty state). */
  isEmpty = true;

  /** The path at its own universal address, where it can be followed step by step. */
  pathHref = '';

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['node']) {
      this.buildOutline();
    }
  }

  private buildOutline(): void {
    const body = this.parseBody(this.node?.content);
    const rawSections = body?.sections ?? [];

    this.pathHref = eprToUniversalHref(parseEpr(this.node.id));
    this.sections = rawSections.filter(isSection).map(section => this.toOutlineSection(section));

    // Empty when no section carries displayable content (a section is only
    // meaningful here if it has a heading or at least one linkable item).
    this.isEmpty = !this.sections.some(s => !!s.title || s.lessons.length > 0);
    if (this.sections.length > 0) this.readNames(this.sections[0]);
  }

  /**
   * Tolerantly parse the epr-composite body. `node.content` is a JSON string
   * per the wire contract, but we accept an already-parsed object too (some
   * upstream adapters hydrate it). Any parse failure → undefined (graceful).
   */
  private parseBody(content: string | object | undefined): EprCompositeBody | undefined {
    if (!content) return undefined;

    if (typeof content === 'object') {
      return content as EprCompositeBody;
    }

    try {
      const parsed = JSON.parse(content) as unknown;
      if (parsed && typeof parsed === 'object') {
        return parsed as EprCompositeBody;
      }
      return undefined;
    } catch {
      return undefined;
    }
  }

  private toOutlineSection(section: Section): OutlineSection {
    return {
      id: section.id,
      title: section.title,
      description: section.description,
      estimatedDuration: section.estimatedDuration,
      lessons: this.toLessons(section, false),
    };
  }

  /** Steps can sit in a section or in any section inside it, so walk all the way down. */
  private toLessons(section: Section, titled: boolean): OutlineLesson[] {
    const items = (section.items ?? []).filter(
      (item): item is Item => !!item && typeof item.ref === 'string'
    );
    const own: OutlineLesson = {
      id: section.id,
      title: titled ? section.title : undefined,
      description: titled ? section.description : undefined,
      items: items.map((item, i) =>
        this.toOutlineItem(item, items.length === 1 ? section.title : undefined, i + 1)
      ),
    };
    const nested = (section.sections ?? []).filter(isSection);
    return [
      ...(items.length > 0 ? [own] : []),
      ...nested.flatMap(child => this.toLessons(child, true)),
    ];
  }

  private toOutlineItem(item: Item, lessonTitle: string | undefined, index: number): OutlineItem {
    // parseEpr normalizes `epr:`-prefixed and bare refs to a head-tier EprRef;
    // the minter then produces the universal /epr/{id} address.
    const ref = parseEpr(item.ref);
    return {
      ref: item.ref,
      step: { index, id: ref.id, title: item.title },
      lessonTitle,
      narrative: item.narrative,
      href: eprToUniversalHref(ref),
    };
  }

  /**
   * What the author called it, else its record's own title, else its lesson's title when it
   * is all the lesson holds. Never its id.
   */
  nameOf({ step, lessonTitle }: OutlineItem): string {
    const record = this.records.get(step.id);
    return stepName(
      step,
      record?.title ? record : { standing: 'not-read', title: lessonTitle },
      step.index
    );
  }

  isHeld({ step }: OutlineItem): boolean {
    return this.records.get(step.id)?.standing === 'held';
  }

  /** Names are on the records, so they are read when a reader opens the section. */
  readNames(section: OutlineSection, event?: Event): void {
    if (event && !(event.target as HTMLDetailsElement).open) return;
    this.records.read(section.lessons.flatMap(lesson => lesson.items.map(item => item.step.id)));
  }
}

function isSection(section: Section | undefined): section is Section {
  return !!section && typeof section.id === 'string';
}
