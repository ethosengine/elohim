import { Injectable, Signal, signal } from '@angular/core';

/** The Contents of the text now being read. */
export interface ReadingContents {
  readonly open: Signal<boolean>;
  /** Open or close it; closing gives the keyboard back to `opener`. */
  toggle(opener: HTMLElement): void;
}

/**
 * Where the page around an embedded text offers its Contents. A page with a bar of its
 * own sets `placed` and draws the button there from `current`; until one does, the text
 * keeps its button at its own foot.
 */
@Injectable({ providedIn: 'root' })
export class ReadingContentsService {
  /** Null while the text on the page is too short to need one. */
  readonly current = signal<ReadingContents | null>(null);
  readonly placed = signal(false);
}
