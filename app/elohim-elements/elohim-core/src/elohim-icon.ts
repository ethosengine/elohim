import { css, html, LitElement, nothing } from 'lit';
import { property, state } from 'lit/decorators.js';

import { iconGlyph } from './icons/icon-names.js';

/** The family `icons/elohim-icons.css` declares. */
const ICON_FAMILY = 'Elohim Icons';

/** Drawings that point along the reading direction, and so turn round in right-to-left text. */
const DIRECTIONAL: ReadonlySet<string> = new Set([
  'arrow_back',
  'arrow_forward',
  'arrow_left',
  'arrow_outward',
  'arrow_right',
  'chevron_left',
  'chevron_right',
  'keyboard_double_arrow_left',
  'keyboard_double_arrow_right',
  'open_in_new',
  'skip_next',
  'undo',
]);

let face: Promise<boolean> | undefined;

async function loadFace(): Promise<boolean> {
  // `load()` answers with the faces it loaded: none when the page never declared the family.
  return document.fonts
    .load(`1em "${ICON_FAMILY}"`, 'home')
    .then(faces => faces.length > 0)
    .catch(() => false);
}

async function whenPageLoaded(): Promise<void> {
  if (document.readyState === 'complete') return;
  await new Promise(resolve => {
    window.addEventListener('load', resolve, { once: true });
  });
}

async function findFace(): Promise<boolean> {
  if (!('fonts' in document)) return false;
  if (await loadFace()) return true;
  // The stylesheet that declares the face may still be on its way.
  await whenPageLoaded();
  const found = await loadFace();
  if (!found) face = undefined; // let a later icon ask again
  return found;
}

async function iconFace(): Promise<boolean> {
  face ??= findFace();
  return face;
}

/**
 * <elohim-icon> - one drawing from the shared icon face.
 *
 * `name` is a concept (`household`, `commitment`, `learning`; see ICON_CONCEPTS) or a drawing
 * (`search`, `close`; see ICON_GLYPHS). It takes the colour and size of the text around it.
 *
 * It is decorative unless `label` is set: beside visible words it adds nothing for a screen
 * reader, so say nothing. Set `label` only when the icon stands alone and is not already inside a
 * control that has a name.
 *
 * The name itself is never shown. Until the face has loaded, or when the name is unknown, the
 * element is an empty box of the same size, so nothing moves and nobody reads "cloud_sync".
 *
 * @element elohim-icon
 *
 * @prop {string} name  - Concept or drawing name
 * @prop {string} label - What the icon means, when no words beside it say so
 *
 * @csspart glyph - The drawn icon
 *
 * @cssprop --elohim-icon-size  - Side of the square box (default: 1.25em, so it follows the text)
 * @cssprop --elohim-icon-color - Icon colour (default: currentColor)
 *
 * @capabilityMaxLens simple
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en, es, he
 * @capabilityMaxStimulus still
 * @capabilityTextuality symbolic
 * @capabilityRequiredStandings pilot | steward | elohim-support
 * @capabilityContentCertainty not-observed
 * @capabilityStates empty:designed, loading:designed, error:designed, stale:n/a, contested:n/a, offline:designed, unauthorized:n/a
 */
export class ElohimIcon extends LitElement {
  @property() name = '';
  @property() label = '';

  @state() private faceReady = false;

  static override readonly styles = css`
    :host {
      --_size: var(--elohim-icon-size, 1.25em);

      display: inline-block;
      flex-shrink: 0;
      inline-size: var(--_size);
      block-size: var(--_size);
      overflow: hidden;
      line-height: 1;
      vertical-align: -0.25em;
      color: var(--elohim-icon-color, currentColor);
      user-select: none;
    }

    :host([hidden]) {
      display: none;
    }

    [part='glyph'] {
      display: block;
      inline-size: 1em;
      block-size: 1em;
      margin-inline: auto;
      font: normal 400 var(--_size) / 1 'Elohim Icons';
      font-feature-settings: 'liga';
      letter-spacing: normal;
      text-transform: none;
      white-space: nowrap;
      direction: ltr;
      -webkit-font-smoothing: antialiased;
    }

    /* Generated content, so the name is never page text: not read, not copied, not matched. */
    [part='glyph']::before {
      content: attr(data-glyph) / '';
    }

    :host(:dir(rtl)) [data-directional] {
      transform: scaleX(-1);
    }
  `;

  override connectedCallback(): void {
    super.connectedCallback();
    if (this.faceReady) return;
    void iconFace().then(ready => {
      this.faceReady = ready;
    });
  }

  override render() {
    const glyph = iconGlyph(this.name);
    const drawn = this.faceReady ? glyph : undefined;
    return html`
      <span
        part="glyph"
        role=${this.label ? 'img' : nothing}
        aria-label=${this.label || nothing}
        aria-hidden=${this.label ? nothing : 'true'}
        data-glyph=${drawn ?? nothing}
        ?data-directional=${glyph !== undefined && DIRECTIONAL.has(glyph)}
      ></span>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-icon': ElohimIcon;
  }
}
