import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

/** The words for a figure: null or undefined is "Not measured", and zero is a real zero. */
export function figureText(
  value: number | string | null | undefined,
  digits = 0,
  missing = 'Not measured'
): string {
  if (value === null || value === undefined || value === '') return missing;
  if (typeof value === 'string') return value;
  if (!Number.isFinite(value)) return missing;
  return value.toLocaleString(undefined, { maximumFractionDigits: digits });
}

/** The words for a ratio of 0 to 1 as a percentage. Not for figures that arrive as 0 to 100. */
export function percentText(ratio: number | null, digits = 0): string {
  // One person in thousands is not none.
  const least = 10 ** -digits;
  if (ratio !== null && ratio > 0 && ratio * 100 < least / 2) return `Under ${least}%`;
  return ratio === null ? figureText(null) : `${figureText(ratio * 100, digits)}%`;
}

/**
 * One figure and what it counts. Say nothing measured it by passing null, never 0.
 *
 *   <app-figure label="Cache hit rate" [value]="cache.hitRatePercent" unit="%" [digits]="1" />
 */
@Component({
  selector: 'app-figure',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <span class="label">{{ label() }}</span>
    <span class="value" [class.value--missing]="missing()">
      {{ text() }}
      @if (unit() && !missing()) {
        <span class="unit">{{ unit() }}</span>
      }
    </span>
    @if (note()) {
      <span class="note">{{ note() }}</span>
    }
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      gap: var(--el-space-2xs);
      min-width: 0;
    }

    .label,
    .note {
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }

    .value {
      color: var(--el-text-strong);
      font-size: 1.25rem;
      font-weight: 600;
      overflow-wrap: anywhere;
    }

    .value--missing {
      color: var(--el-text-muted);
      font-size: 1rem;
      font-weight: 400;
    }

    .unit {
      font-size: 0.875rem;
      font-weight: 400;
    }
  `,
})
export class FigureComponent {
  readonly label = input.required<string>();
  readonly value = input.required<number | string | null | undefined>();
  readonly unit = input('');
  /** Decimal places a number may show. */
  readonly digits = input(0);
  /** What the figure covers, such as "since this doorway started". */
  readonly note = input('');
  /** The words for no value, where "Not measured" does not fit. */
  readonly missingText = input('Not measured');

  protected readonly missing = computed(() => figureText(this.value(), this.digits(), '') === '');
  protected readonly text = computed(() =>
    figureText(this.value(), this.digits(), this.missingText())
  );
}
