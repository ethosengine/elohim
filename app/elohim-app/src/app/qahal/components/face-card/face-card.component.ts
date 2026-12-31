import { CommonModule } from '@angular/common';
import { Component, EventEmitter, Input, OnChanges, Output, SimpleChanges } from '@angular/core';

/**
 * FaceCardComponent - Identity card with initials-based avatar
 *
 * Shows a person's identity with a colored circle derived from their name.
 * Supports optional profile photo, subtitle (household name), and role tag.
 */
@Component({
  selector: 'app-face-card',
  standalone: true,
  imports: [CommonModule],
  template: `
    <button
      class="face-card"
      type="button"
      (click)="selected.emit(humanId)"
      [attr.aria-label]="'Select ' + displayName"
    >
      <div class="avatar" [style.background-color]="avatarColor">
        @if (profilePhotoUrl) {
          <img [src]="profilePhotoUrl" [alt]="displayName" class="avatar-img" />
        } @else {
          <span class="initials">{{ initials }}</span>
        }
      </div>
      <span class="name">{{ displayName }}</span>
      @if (subtitle) {
        <span class="subtitle">{{ subtitle }}</span>
      }
      @if (roleTag) {
        <span class="role-tag" [class.leader]="roleTag === 'leader'">{{ roleTag }}</span>
      }
    </button>
  `,
  styles: [
    `
      .face-card {
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 0.375rem;
        padding: 0.75rem;
        border: 1px solid var(--el-border);
        border-radius: 12px;
        background: var(--el-surface);
        cursor: pointer;
        transition:
          transform 0.15s,
          box-shadow 0.15s;
        width: 100%;
        font-family: inherit;
        color: inherit;
      }

      .face-card:hover {
        transform: translateY(-2px);
        box-shadow: var(--el-shadow-soft);
      }

      .face-card:focus-visible {
        outline: 2px solid var(--el-action);
        outline-offset: 2px;
      }

      .avatar {
        width: 56px;
        height: 56px;
        border-radius: 50%;
        display: flex;
        align-items: center;
        justify-content: center;
        overflow: hidden;
        flex-shrink: 0;
      }

      .avatar-img {
        width: 100%;
        height: 100%;
        object-fit: cover;
      }

      .initials {
        color: var(--el-on-action);
        font-weight: 600;
        font-size: 1.125rem;
        user-select: none;
      }

      .name {
        font-size: 0.8125rem;
        font-weight: 500;
        text-align: center;
        color: var(--el-text-strong);
        line-height: 1.3;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        max-width: 100%;
      }

      .subtitle {
        font-size: 0.6875rem;
        color: var(--el-text);
        text-align: center;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        max-width: 100%;
      }

      .role-tag {
        font-size: 0.625rem;
        padding: 0.125rem 0.5rem;
        border-radius: 9999px;
        background: var(--el-surface);
        color: var(--el-text);
        text-transform: capitalize;
      }

      .role-tag.leader {
        background: var(--el-action);
        color: var(--el-on-action);
      }
    `,
  ],
})
export class FaceCardComponent implements OnChanges {
  @Input({ required: true }) humanId!: string;
  @Input({ required: true }) displayName!: string;
  @Input() profilePhotoUrl: string | null = null;
  @Input() subtitle: string | null = null;
  @Input() roleTag: string | null = null;

  @Output() selected = new EventEmitter<string>();

  initials = '';
  avatarColor = '';

  /** Avatar grounds. Each one is held readable under --el-on-action by the palette's contrast test. */
  private static readonly COLORS = [
    'var(--el-action)',
    'var(--el-info)',
    'var(--el-caution)',
    'var(--el-warm)',
    'var(--el-rest)',
  ];

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['displayName']) {
      this.initials = FaceCardComponent.computeInitials(this.displayName);
      this.avatarColor = FaceCardComponent.computeColor(this.displayName);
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
