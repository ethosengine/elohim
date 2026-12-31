/**
 * Library B designed story — elohim-state-panel
 *
 * The five states in the household's words, as the apps show them. Values come
 * from projects/graphos/tokens (binding.css, elements-state.css); nothing is
 * bound here.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html, type TemplateResult } from 'lit';

import 'elohim-core/register';

import { inBothThemes, inTheme } from '../../foundations/__docs__/theme-frame';

const loading = html`
  <elohim-state-panel state="loading">
    <p slot="heading">Finding your neighbors</p>
  </elohim-state-panel>
`;

const empty = html`
  <elohim-state-panel state="empty">
    <h2 slot="heading">Your household is the first here</h2>
    <p>When a neighbor joins the garden club, you will see them on this page.</p>
    <a slot="action" href="#invite">Invite a neighbor</a>
    <a slot="action" href="#groups">See other groups</a>
  </elohim-state-panel>
`;

const couldNotLoad = html`
  <elohim-state-panel state="could-not-load">
    <h2 slot="heading">The directory could not be loaded</h2>
    <p>We could not reach your community just now. Try again in a moment.</p>
    <a slot="action" href="#community">Back to Community</a>
  </elohim-state-panel>
`;

const notPermitted = html`
  <elohim-state-panel state="not-permitted">
    <h2 slot="heading">This lesson is kept within the Dowell household</h2>
    <p>If you belong to the household, sign in and it will open.</p>
    <a slot="action" href="#sign-in">Sign in</a>
  </elohim-state-panel>
`;

const notBuilt = html`
  <elohim-state-panel state="not-built">
    <h2 slot="heading">Shared insurance is not built yet</h2>
    <p>
      Households will be able to pool what they set aside for hard times. There is nothing to use
      here today.
    </p>
    <a slot="action" href="#shefa">Back to what your household holds</a>
  </elohim-state-panel>
`;

const meta: Meta = {
  title: 'Designed/Core/elohim-state-panel',
  parameters: {
    docs: {
      description: {
        component:
          'Say what happened, then the next step. Never blame, never a code, never "nothing here" when the truth is ' +
          '"we could not reach it". The mark draws on the constellation: one star with lines waiting for company, a ' +
          'broken line, a star outside the circle, a figure only sketched.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

const story = (render: TemplateResult): Story => ({
  decorators: [inBothThemes],
  render: () => render,
});

export const Loading = story(loading);
export const Empty = story(empty);
export const CouldNotLoad = story(couldNotLoad);
export const NotPermitted = story(notPermitted);
export const NotBuilt = story(notBuilt);

export const InsideACard: Story = {
  name: 'Compact, inside a page',
  decorators: [inBothThemes],
  render: () => html`
    <elohim-card-grid surface>
      <section>
        <elohim-page-header variant="section">
          <h3 slot="heading">Related lessons</h3>
        </elohim-page-header>
        <elohim-state-panel compact state="empty">
          <p slot="heading">No related lessons yet</p>
          <p>They appear as neighbors connect this one to others.</p>
        </elohim-state-panel>
      </section>
      <section>
        <elohim-page-header variant="section">
          <h3 slot="heading">Who holds this</h3>
        </elohim-page-header>
        <elohim-state-panel compact state="could-not-load">
          <p slot="heading">We could not count the households</p>
          <p>The lesson itself is still open.</p>
        </elohim-state-panel>
      </section>
    </elohim-card-grid>
  `,
};

export const Phone: Story = {
  decorators: [inTheme('light')],
  render: () => couldNotLoad,
  globals: { viewport: { value: 'phone' } },
};

export const Hebrew: Story = {
  decorators: [inBothThemes],
  render: () => html`
    <div dir="rtl" lang="he">
      <elohim-state-panel state="empty">
        <h2 slot="heading">משק הבית שלך הראשון כאן</h2>
        <p>כששכן יצטרף למועדון הגינון, הוא יופיע בדף הזה.</p>
        <a slot="action" href="#invite">להזמין שכן</a>
      </elohim-state-panel>
    </div>
  `,
};
