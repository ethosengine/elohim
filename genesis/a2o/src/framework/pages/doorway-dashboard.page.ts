/**
 * DoorwayDashboardPage — page object for the doorway admin dashboard.
 *
 * Encapsulates tab switching, refresh, and error handling for the dashboard
 * at `/threshold/dashboard` on the doorway app.
 */

import { BasePage } from './base.page.js';
import { DOORWAY_DASHBOARD } from './selectors.js';

const TAB_MAP = {
  overview: DOORWAY_DASHBOARD.TAB_OVERVIEW,
  nodes: DOORWAY_DASHBOARD.TAB_NODES,
  users: DOORWAY_DASHBOARD.TAB_USERS,
  federation: DOORWAY_DASHBOARD.TAB_FEDERATION,
} as const;

/** The dashboard's four tabs. */
export type DashboardTab = keyof typeof TAB_MAP;

function isDashboardTab(name: string): name is DashboardTab {
  return Object.hasOwn(TAB_MAP, name);
}

export class DoorwayDashboardPage extends BasePage {
  /** Wait for the overview tab to become visible (dashboard loaded). */
  async waitForReady(): Promise<void> {
    await this.testId(DOORWAY_DASHBOARD.TAB_OVERVIEW).waitFor({
      state: 'visible',
      timeout: 15_000,
    });
  }

  /** Open a dashboard tab by name, and wait until the page marks it as the open one. */
  async switchTab(name: string): Promise<void> {
    if (!isDashboardTab(name)) {
      const tabs = Object.keys(TAB_MAP).join(', ');
      throw new Error(`The dashboard has no "${name}" tab. Its tabs are: ${tabs}.`);
    }
    const testid = TAB_MAP[name];
    await this.testId(testid).click();
    await this.locate(`[data-testid="${testid}"][aria-selected="true"]`).waitFor({
      state: 'visible',
      timeout: 5_000,
    });
  }

  /** The tab the page marks as selected, or null when it marks none. */
  async activeTab(): Promise<DashboardTab | null> {
    for (const name of Object.keys(TAB_MAP).filter(isDashboardTab)) {
      if ((await this.testId(TAB_MAP[name]).getAttribute('aria-selected')) === 'true') return name;
    }
    return null;
  }

  /** From the Overview, follow the link to what this doorway does not check yet, and open it. */
  async openTopology(): Promise<void> {
    await this.testId(DOORWAY_DASHBOARD.TOPOLOGY_LINK).click();
    // The list is a disclosure: closed, its heading alone already counts as visible.
    await this.locate(`[data-testid="${DOORWAY_DASHBOARD.TOPOLOGY_PANEL}"][open]`).waitFor({
      state: 'visible',
      timeout: 15_000,
    });
  }

  /** What the operator sees beside each thing this doorway does not check yet. */
  async topologyAnswers(): Promise<string[]> {
    const answers = this.testId(DOORWAY_DASHBOARD.TOPOLOGY_PANEL).locator('dd:visible');
    return (await answers.allTextContents()).map(answer => answer.trim());
  }

  async topologyStewardsCount(): Promise<string> {
    const count = this.locate(
      `[data-testid="${DOORWAY_DASHBOARD.TOPOLOGY_STEWARDS_COUNT}"]:visible`
    );
    return (await count.innerText()).trim();
  }

  /** Click the dashboard refresh button. */
  async refresh(): Promise<void> {
    await this.testId(DOORWAY_DASHBOARD.REFRESH).click();
  }

  /** Whether what was set up could not be read. A tab says its own failures itself. */
  async hasError(): Promise<boolean> {
    return this.testId(DOORWAY_DASHBOARD.ERROR_RETRY).isVisible();
  }

  /** Whether the list of what was set up is on the page. It is a closed disclosure. */
  async hasCapabilitiesBadge(): Promise<boolean> {
    return this.testId(DOORWAY_DASHBOARD.CAPABILITIES_BADGE).isVisible();
  }

  /**
   * Read the set of capability chips and their enabled state. They sit in a closed disclosure,
   * so they are in the page without being visible.
   * Returns a map keyed by capability key (e.g. 'orchestrator') -> enabled boolean.
   */
  async readCapabilities(): Promise<Record<string, boolean>> {
    const chips = this.page.locator(`[data-testid^="${DOORWAY_DASHBOARD.CAPABILITY_CHIP_PREFIX}"]`);
    const count = await chips.count();
    const result: Record<string, boolean> = {};
    for (let i = 0; i < count; i++) {
      const chip = chips.nth(i);
      const testId = await chip.getAttribute('data-testid');
      if (!testId) continue;
      const key = testId.replace(DOORWAY_DASHBOARD.CAPABILITY_CHIP_PREFIX, '');
      const enabledAttr = await chip.getAttribute('data-enabled');
      result[key] = enabledAttr === 'true';
    }
    return result;
  }

  /** Whether the placeholder for a specific (disabled) capability is visible. */
  async hasCapabilityPlaceholder(key: string): Promise<boolean> {
    const locator = this.testId(`${DOORWAY_DASHBOARD.CAPABILITY_PLACEHOLDER_PREFIX}${key}`);
    return locator.first().isVisible();
  }

  /** Whether the nodes-tab "No orchestrator" message is visible. */
  async hasNodesNoOrchestrator(): Promise<boolean> {
    return this.testId(DOORWAY_DASHBOARD.NODES_NO_ORCHESTRATOR).isVisible();
  }
}
