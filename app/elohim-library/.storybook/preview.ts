/// <reference types="vite/client" />
import type { Preview } from '@storybook/web-components';

// The shipped token artifact through its one entry, as both app bundles load it: colours,
// binding, faces and what plain HTML looks like. `?inline` hands it over as text, so it can be
// worn and taken off below. main.ts keeps the minifier away from it.
import tokens from '../projects/graphos/tokens/index.css?inline';

// The icon face belongs to the elements, not to the brand: both libraries draw with it.
import 'elohim-core/icons.css';
import 'elohim-core/register';
import { VIEWPORT_ARCHETYPES } from 'elohim-core';

// Viewport archetypes are a first-class matrix dimension, sibling of the
// light/dark theme cells and the a11y gate: the same named set drives the
// element viewport gate (elohim-core/src/testing/viewport.ts), the a2o
// browser steps, the graphos sheet's --viewports bands, and this selector.
const viewportOptions = Object.fromEntries(
  Object.entries(VIEWPORT_ARCHETYPES).map(([key, archetype]) => [
    key,
    {
      name: `${key} (${archetype.width}×${archetype.height} — ${archetype.represents})`,
      styles: { width: `${archetype.width}px`, height: `${archetype.height}px` },
    },
  ])
);

// Library B wears the brand; Library A proves the elements need none. The artifact speaks
// from :root, so it is put on for a Designed story and taken off for any other. A designed
// story picks a theme with <div data-theme="light"> or "dark" and binds nothing itself.
const brand = document.createElement('style');
brand.textContent = tokens;

const preview: Preview = {
  decorators: [
    (story, { title }) => {
      if (title.startsWith('Designed/')) document.head.append(brand);
      else brand.remove();
      return story();
    },
  ],
  parameters: {
    // Behind a Designed story the page is already the ground of the system's theme. These two
    // put the other one there; a Default story has no brand to take them from and ignores them.
    backgrounds: {
      options: {
        light: { name: 'Linen', value: 'var(--el-cream)' },
        dark: { name: 'Deep Sky', value: 'var(--el-night)' },
      },
    },
    a11y: {
      element: '#storybook-root',
      manual: false,
    },
    viewport: {
      options: viewportOptions,
    },
  },
};

export default preview;
