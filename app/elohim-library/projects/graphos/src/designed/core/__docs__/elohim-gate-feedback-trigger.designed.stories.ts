/**
 * Library B designed story — elohim-gate-feedback-trigger
 *
 * The brand comes from projects/graphos/tokens, which .storybook/preview.ts applies to
 * every Designed story. A story picks a theme and binds nothing.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

import { inBothThemes, inTheme } from '../../foundations/__docs__/theme-frame';

const meta: Meta = {
  title: 'Designed/Core/elohim-gate-feedback-trigger',
  parameters: {
    docs: {
      description: {
        component:
          'Library B — brand-bound view of `<elohim-gate-feedback-trigger>`. ' +
          'Colours come from projects/graphos/tokens; the story picks a theme.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

/** Where there is room for words, the button says what it does. */
export const Labelled: Story = {
  name: 'Labelled (both themes)',
  decorators: [inBothThemes],
  render: () => html`
    <elohim-gate-feedback-trigger
      content-id="designed-content-1"
      label="Raise a concern"
    ></elohim-gate-feedback-trigger>
  `,
};

/** A refused send leaves the words in the dialog. Send anything to see it. */
export const RefusedSend: Story = {
  name: 'Refused send (the words stay)',
  decorators: [inTheme('light')],
  render: () => html`
    <elohim-gate-feedback-trigger
      content-id="designed-content-3"
      label="Raise a concern"
      .menuItems=${[
        { type: 'feedback', label: 'Feedback', note: 'Anyone can read what you write here.' },
      ]}
      .onFeedbackSubmit=${() => Promise.reject(new Error('refused'))}
    ></elohim-gate-feedback-trigger>
  `,
};

/** In a crowded toolbar it is an ellipsis, named for a screen reader. */
const ellipsis = () => html`
  <div style="display: flex; justify-content: flex-end; min-block-size: 12rem;">
    <elohim-gate-feedback-trigger content-id="designed-content-2"></elohim-gate-feedback-trigger>
  </div>
`;

export const Light: Story = {
  name: 'Light (Linen)',
  decorators: [inTheme('light')],
  render: ellipsis,
};

export const Dark: Story = {
  name: 'Dark (Night)',
  decorators: [inTheme('dark')],
  render: ellipsis,
};
