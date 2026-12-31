import { Component, Input, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

/**
 * A path's picture. When it has none, or its picture does not load, a drawn cover stands in
 * so that a row of paths stays even. The path's name is beside it, so it says nothing itself.
 */
@Component({
  selector: 'app-path-cover',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    @if (src && src !== failedSrc) {
      <img [src]="src" alt="" loading="lazy" (error)="failedSrc = src" />
    } @else {
      <elohim-icon name="path"></elohim-icon>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        align-items: center;
        justify-content: center;
        aspect-ratio: 16 / 9;
        overflow: hidden;
        color: var(--el-action);
        background: linear-gradient(135deg, var(--el-action-soft), var(--el-surface-3));
        border-radius: var(--el-radius-sm);
        font-size: 3rem;
      }

      /* Covers are often logos, so nothing may be cropped away. */
      img {
        width: 100%;
        height: 100%;
        object-fit: contain;
      }
    `,
  ],
})
export class PathCoverComponent {
  @Input() src: string | undefined;

  failedSrc: string | undefined;
}
