import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

/**
 * An account's or a doorway's address that has to wrap somewhere: before the @ and after a dot,
 * and not in the middle of a word. Each part is an element, because words written straight into
 * the template would bring its spaces into the address.
 */
@Component({
  selector: 'app-address',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @for (part of parts(); track $index) {
      <span [textContent]="part"></span>
      @if (!$last) {
        <wbr />
      }
    }
  `,
  styles: `
    :host {
      overflow-wrap: anywhere;
    }
  `,
})
export class AddressComponent {
  readonly address = input.required<string>();
  protected readonly parts = computed(() => this.address().split(/(?=@)|(?<=\.)/));
}
