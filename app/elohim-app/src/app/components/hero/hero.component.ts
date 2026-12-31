import {
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';

// @coverage: 100.0% (2026-02-24)

import 'elohim-core/register';
import { personName } from 'elohim-core';

import { ExternalEmbedComponent } from '@app/elohim/components/external-embed/external-embed.component';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

type VideoId = 'summary' | 'deepDive';

interface HeroVideo {
  url: string;
  title: string;
  /** The film one step away, and what its button says. */
  other: VideoId;
  otherLabel: string;
  testids: { back: string; other: string };
}

const VIDEOS: Record<VideoId, HeroVideo> = {
  summary: {
    url: 'https://www.youtube.com/embed/6g6v7ZMEAxk',
    title:
      'The Elohim Protocol: Reimagining Digital Infrastructure for Human Flourishing & the Care Economy',
    other: 'deepDive',
    otherLabel: 'Watch the 51 minute conversation',
    testids: { back: 'hero-video-back', other: 'hero-deep-dive' },
  },
  deepDive: {
    url: 'https://www.youtube.com/embed/sVXwZ087ffA',
    title: 'Elohim Protocol Deep Dive: a 51 minute conversation',
    other: 'summary',
    otherLabel: 'Watch the 7 minute summary',
    testids: { back: 'hero-deep-dive-back', other: 'hero-summary' },
  },
};

@Component({
  selector: 'app-hero',
  imports: [ExternalEmbedComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './hero.component.html',
  styleUrl: './hero.component.css',
})
export class HeroComponent {
  private readonly injector = inject(Injector);
  private readonly me = inject(SignedInPersonService);

  /** The learning path itself. The record about it is one of the cards further down. */
  readonly journeyHref = '/lamad/path/elohim-protocol'; // route-literal-ok: cross-bundle mount link, not a minted content link
  readonly learningHref = '/lamad/me'; // route-literal-ok: cross-bundle mount link, not a minted content link

  readonly signedIn = this.me.isSignedIn;
  /** What to call the person, or '' when nobody is signed in or no name has arrived. */
  readonly memberName = computed(() => personName(this.me.person()?.displayName));

  private readonly showing = signal<VideoId | null>(null);
  /** The film on offer, or null while the page shows its own words. */
  readonly video = computed(() => {
    const id = this.showing();
    return id && VIDEOS[id];
  });

  private readonly videoPanel = viewChild<ElementRef<HTMLElement>>('videoPanel');
  private readonly watchButton = viewChild<ElementRef<HTMLElement>>('watch');

  /** Offer a film. Focus goes with it, because the button that was pressed is gone. */
  open(id: VideoId): void {
    this.showing.set(id);
    this.focusNext(() => this.videoPanel());
  }

  closeVideo(): void {
    this.showing.set(null);
    this.focusNext(() => this.watchButton());
  }

  private focusNext(target: () => ElementRef<HTMLElement> | undefined): void {
    afterNextRender(() => target()?.nativeElement.focus(), { injector: this.injector });
  }
}
