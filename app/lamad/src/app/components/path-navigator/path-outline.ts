import { ContentNode } from '../../models/content-node.model';
import { LearningPath, PathSection } from '../../models/learning-path.model';

/** One step of a path, where `index` is its place in the whole path (the number in its address). */
export interface OutlineStep {
  index: number;
  id: string;
  /** The title the path's author wrote for it, which may be only its id in title case. */
  title?: string;
  /** What finishes it, as the author wrote it (`score` and `interaction` mark practice). */
  criteria?: string;
}

/** A titled run of steps. A chapter that lists its steps directly is its own single lesson. */
export interface OutlineLesson {
  id: string;
  title: string;
  description?: string;
  estimatedDuration?: string;
  optional: boolean;
  /** True when this lesson is the chapter itself, so its title is already on the page. */
  isChapter: boolean;
  steps: OutlineStep[];
}

export interface OutlineChapter {
  id: string;
  title: string;
  description?: string;
  estimatedDuration?: string;
  optional: boolean;
  lessons: OutlineLesson[];
}

/**
 * A path as a person reads it: chapters of lessons of steps. Steps are numbered in the
 * order `parsePathView` numbers them, a section's own steps before its sub-sections'.
 */
export function pathOutline(path: LearningPath): OutlineChapter[] {
  let index = 0;

  const lessonsOf = (section: PathSection, isChapter: boolean): OutlineLesson[] => {
    const own: OutlineLesson[] = section.items?.length
      ? [
          {
            id: section.id,
            title: section.title,
            description: section.description,
            estimatedDuration: section.estimatedDuration,
            optional: section.optional ?? false,
            isChapter,
            steps: section.items.map(item => ({
              index: index++,
              id: item.ref.replace(/^epr:/, ''),
              title: item.title,
              criteria: item.completionCriteria?.type,
            })),
          },
        ]
      : [];
    return [...own, ...(section.sections ?? []).flatMap(child => lessonsOf(child, false))];
  };

  return (path.sections ?? []).map(section => ({
    id: section.id,
    title: section.title,
    description: section.description,
    estimatedDuration: section.estimatedDuration,
    optional: section.optional ?? false,
    lessons: lessonsOf(section, true),
  }));
}

/** What a person can do with a step: open it, be told it is held, or be told it did not arrive. */
export type StepStanding = 'open' | 'held' | 'not-read';

/** What reading a step's record told us. `title` and `contentType` are known only for an open one. */
export interface StepRecord {
  standing: StepStanding;
  title?: string;
  contentType?: string;
}

/**
 * The loader answers a refused or failed read with a stand-in node instead of an error.
 * It says which by tag, so its text must never be shown as if it were the lesson.
 */
export function readRecord(node: ContentNode | null | undefined): StepRecord {
  if (!node) return { standing: 'not-read' };
  if (node.contentType === 'placeholder') {
    return { standing: node.tags?.includes('held') ? 'held' : 'not-read' };
  }
  return { standing: 'open', title: node.title, contentType: node.contentType };
}

const words = (text: string): string =>
  text
    .toLowerCase()
    .replaceAll(/[^\p{L}\p{N}]+/gu, ' ')
    .trim();

/** "Quiz Who Are You" for `quiz-who-are-you`: the file's name, which names nothing to a reader. */
function isOnlyTheId(title: string, id: string): boolean {
  return words(title) === words(id);
}

/**
 * The name a step goes by: what the author called it, else the record's own title, else its
 * place in the lesson. Never its id, nor its id written in title case.
 */
export function stepName(
  step: OutlineStep,
  record: StepRecord | undefined,
  position: number
): string {
  const given = [step.title, record?.title].find(title => title && !isOnlyTheId(title, step.id));
  return given ?? `Step ${position}`;
}
