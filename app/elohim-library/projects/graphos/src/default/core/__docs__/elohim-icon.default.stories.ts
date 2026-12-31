/**
 * Library A default story — elohim-icon
 *
 * Proves the element needs no brand: it takes the colour and the size of the text around it.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { ICON_CONCEPTS, ICON_GLYPHS } from 'elohim-core/icons';
import { html } from 'lit';

import 'elohim-core/register';

const meta: Meta = {
  title: 'Default/Core/elohim-icon',
  argTypes: {
    name: { control: 'select', options: [...Object.keys(ICON_CONCEPTS), ...ICON_GLYPHS] },
    label: { control: 'text' },
  },
  args: { name: 'household', label: '' },
  render: ({ name, label }) => html`
    <elohim-icon name=${name} label=${label}></elohim-icon>
  `,
  parameters: {
    docs: {
      description: {
        component: `
\`<elohim-icon name label>\` draws one icon from the shared face.

\`name\` is a concept (\`household\`, \`commitment\`) or a drawing (\`search\`, \`close\`). Leave
\`label\` out beside visible words; set it when the icon stands alone outside a named control.
The name itself is never shown: before the face arrives, or for an unknown name, the element is an
empty box of the same size.

**Override surface:** \`--elohim-icon-size\`, \`--elohim-icon-color\`.
        `.trim(),
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Default: Story = {};

export const FollowsTheText: Story = {
  render: () => html`
    <p style="font-size: 0.875rem">
      <elohim-icon name="search"></elohim-icon>
      Small text
    </p>
    <p>
      <elohim-icon name="search"></elohim-icon>
      Body text
    </p>
    <h2>
      <elohim-icon name="search"></elohim-icon>
      A heading
    </h2>
  `,
};

export const Labelled: Story = {
  args: { name: 'private', label: 'Only you can see this' },
};

export const UnknownName: Story = {
  render: () => html`
    <p>
      [
      <elohim-icon name="no_such_icon"></elohim-icon>
      ] keeps its place
    </p>
  `,
};

export const Dark: Story = {
  decorators: [
    story => html`
      <div style="background: Canvas; color: CanvasText; color-scheme: dark; padding: 1.5rem">
        ${story()}
      </div>
    `,
  ],
};

export const RTLCanary: Story = {
  render: () => html`
    <p dir="rtl" lang="he">
      <elohim-icon name="arrow_forward"></elohim-icon>
      <elohim-icon name="search"></elohim-icon>
    </p>
  `,
};

export const CustomTheme: Story = {
  render: () => html`
    <elohim-icon
      name="commons"
      style="--elohim-icon-size: 64px; --elohim-icon-color: LinkText"
    ></elohim-icon>
  `,
};
