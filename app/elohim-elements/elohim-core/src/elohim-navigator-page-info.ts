/**
 * Page-info slot: a place in the bar for the runtime's page-info chip.
 *
 * The doorway injects the chip into the page (`#elohim-omni .omni-chip`) and
 * fixes it to the top centre of the window, where it used to sit on top of
 * whatever the bar or the page had there. The navigator keeps an empty box of
 * the chip's own width in its row and publishes where that box is, and one
 * document rule moves the chip into it:
 *
 *   --elohim-page-info-x     left edge of the box, from the window's left
 *   --elohim-page-info-y     middle of the box, from the window's top
 *   --elohim-page-info-width the room the chip may take
 *
 * There the chip is part of the bar: it lies just above it, so whatever covers
 * the bar (an open drawer, a dialog) covers the chip too.
 *
 * Without an injected chip no room is kept. The chip can come to read these
 * properties itself, and then the document rule here can go.
 */

const CONTEXT_ID = 'elohim-omni-context';
const CHROME_ID = 'elohim-omni';
const STYLE_ID = 'elohim-page-info-slot-style';
const SLOT_ATTRIBUTE = 'data-elohim-page-info-slot';

const DOCUMENT_RULE = `
html[${SLOT_ATTRIBUTE}] #${CHROME_ID}:not([data-omni-state='expanded']) {
  z-index: calc(var(--elohim-nav-z, 100) + 1);
}
html[${SLOT_ATTRIBUTE}] #${CHROME_ID}:not([data-omni-state='expanded']) .omni-chip {
  left: var(--elohim-page-info-x);
  top: var(--elohim-page-info-y);
  transform: translateY(-50%);
  opacity: 1;
  box-sizing: border-box;
  min-height: 32px;
  max-width: var(--elohim-page-info-width);
  overflow: hidden;
}
html[${SLOT_ATTRIBUTE}] #${CHROME_ID} .omni-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
html[${SLOT_ATTRIBUTE}='compact'] #${CHROME_ID} .omni-label { display: none; }
`;

/** Has the runtime put a page-info chip on this page, or said that it will? */
export function hasPageInfoChip(): boolean {
  return Boolean(document.getElementById(CONTEXT_ID) ?? document.getElementById(CHROME_ID));
}

/** Move the chip into `box`, or let go of it when there is no box. */
export function placePageInfoChip(box: HTMLElement | null, compact: boolean): void {
  const root = document.documentElement;
  const rect = box?.getBoundingClientRect();
  if (!rect || rect.width === 0) {
    root.removeAttribute(SLOT_ATTRIBUTE);
    return;
  }
  if (!document.getElementById(STYLE_ID)) {
    const style = document.createElement('style');
    style.id = STYLE_ID;
    style.textContent = DOCUMENT_RULE;
    document.head.append(style);
  }
  root.setAttribute(SLOT_ATTRIBUTE, compact ? 'compact' : 'full');
  root.style.setProperty('--elohim-page-info-x', `${Math.round(rect.left)}px`);
  root.style.setProperty('--elohim-page-info-y', `${Math.round(rect.top + rect.height / 2)}px`);
  root.style.setProperty('--elohim-page-info-width', `${Math.round(rect.width)}px`);
}
