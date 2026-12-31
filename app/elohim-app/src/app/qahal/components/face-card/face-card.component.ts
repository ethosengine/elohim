import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component, Input, OnChanges, SimpleChanges } from '@angular/core';

import { plainWords } from '../../utils/plain-words';
import { UNNAMED_PERSON, shownName } from '../../utils/shown-name';

/** A card has room for a few interests. */
const INTERESTS_SHOWN = 3;

/**
 * One person: their picture or initials, their name, and what they say about themselves.
 *
 * It draws the inside of a card. The card itself is the `elohim-card-grid surface`
 * around it, or nothing when it stands in a list. There is no page for a person yet,
 * so it leads nowhere and does not look as if it did.
 */
@Component({
  selector: 'app-face-card',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <div class="avatar" [style.background-color]="name ? avatarColor : null">
      @if (profilePhotoUrl) {
        <img [src]="profilePhotoUrl" alt="" class="avatar-img" />
      } @else if (name) {
        <span class="initials" aria-hidden="true">{{ initials }}</span>
      } @else {
        <elohim-icon name="person"></elohim-icon>
      }
    </div>
    <div class="words">
      <p class="name" [class.name--missing]="!name">{{ name ?? unnamed }}</p>
      @if (subtitle) {
        <p class="subtitle">{{ subtitle }}</p>
      }
      @if (roleTag) {
        <p class="subtitle">{{ plainWords(roleTag) }}</p>
      }
      @if (bio) {
        <p class="bio">{{ bio }}</p>
      }
      @if (interestWords; as words) {
        <p class="interests">Cares about {{ words }}</p>
      }
    </div>
  `,
  styles: `
    :host {
      display: flex;
      align-items: flex-start;
      gap: var(--el-space-sm);
      min-inline-size: 0;
    }

    .avatar {
      display: grid;
      flex: none;
      place-items: center;
      inline-size: 3rem;
      block-size: 3rem;
      overflow: hidden;
      border-radius: 50%;
      background: var(--el-surface-3);
      color: var(--el-text);
      font-size: 1.25rem;
    }

    .avatar-img {
      inline-size: 100%;
      block-size: 100%;
      object-fit: cover;
    }

    .initials {
      color: var(--el-on-action);
      font-size: 1rem;
      font-weight: 600;
    }

    .words {
      display: grid;
      gap: var(--el-space-2xs);
      min-inline-size: 0;
      overflow-wrap: anywhere;
    }

    p {
      margin: 0;
    }

    .name {
      color: var(--el-text-strong);
      font-weight: 600;
    }

    .name--missing {
      color: var(--el-text);
      font-weight: 400;
    }

    .subtitle,
    .interests {
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }

    .bio {
      font-size: 0.9375rem;
    }
  `,
})
export class FaceCardComponent implements OnChanges {
  @Input({ required: true }) humanId!: string;
  /** The name as the node holds it. An id in its place is not shown. */
  @Input({ required: true }) displayName!: string | null;
  @Input() profilePhotoUrl: string | null = null;
  @Input() subtitle: string | null = null;
  @Input() roleTag: string | null = null;
  @Input() bio: string | null = null;
  @Input() interests: readonly string[] = [];
  /** What to call someone whose record has no name. */
  @Input() unnamed = UNNAMED_PERSON;

  name: string | null = null;
  initials = '';
  avatarColor = '';
  interestWords = '';

  readonly plainWords = plainWords;

  /** Avatar grounds. Each one is held readable under --el-on-action by the palette's contrast test. */
  private static readonly COLORS = [
    'var(--el-action)',
    'var(--el-info)',
    'var(--el-caution)',
    'var(--el-warm)',
    'var(--el-rest)',
  ];

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['displayName'] || changes['humanId']) {
      this.name = shownName(this.displayName, this.humanId);
      this.initials = FaceCardComponent.computeInitials(this.name ?? '');
      this.avatarColor = FaceCardComponent.computeColor(this.name ?? '');
    }
    if (changes['interests']) {
      this.interestWords = this.interests
        .slice(0, INTERESTS_SHOWN)
        .map(interest => plainWords(interest).toLowerCase())
        .join(', ');
    }
  }

  static computeInitials(name: string): string {
    if (!name) return '?';
    const parts = name.trim().split(/\s+/);
    if (parts.length >= 2) {
      return (parts[0][0] + parts.at(-1)![0]).toUpperCase();
    }
    return parts[0][0].toUpperCase();
  }

  static computeColor(name: string): string {
    if (!name) return FaceCardComponent.COLORS[0];
    let hash = 0;
    for (let i = 0; i < name.length; i++) {
      // codePointAt is not a drop-in here: this loop steps by UTF-16 unit, and at a
      // surrogate lead codePointAt returns the whole astral code point, so that
      // character would be folded into the hash twice. charCodeAt is correct for
      // unit-wise hashing.
      // eslint-disable-next-line unicorn/prefer-code-point -- see above
      hash = (hash << 5) - hash + name.charCodeAt(i);
      hash |= 0; // Convert to 32-bit integer
    }
    const index = Math.abs(hash) % FaceCardComponent.COLORS.length;
    return FaceCardComponent.COLORS[index];
  }
}
