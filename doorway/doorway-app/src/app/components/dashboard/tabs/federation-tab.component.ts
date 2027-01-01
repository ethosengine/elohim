import { Component, inject, signal } from '@angular/core';

import { ConfirmDialogService } from '../../../core/notifications/confirm-dialog.service';
import { gatewayDomain } from '../../../core/gateway-domain';
import { Read, anyAnswered, type ReadOptions } from '../../../core/read/read';
import { writeProblem, type WriteResult } from '../../../core/read/write';
import type { FederatedDoorway, FederationPeerConfig } from '../../../models/doorway.model';
import { DoorwayAdminService } from '../../../services/doorway-admin.service';
import { ReadNoticeComponent } from '../../shared/read-notice.component';
import type { DashboardTab } from './dashboard-tab';
import { WriteAccess, WriteAccessNoticeComponent } from './write-access';

/** What a doorway lists as its services, in words. An unknown one is shown as it came. */
const SERVICES: Record<string, string> = {
  gateway: 'use in a browser',
  bootstrap: 'finding other devices',
  signal: 'connecting devices',
};

/**
 * The address a person means by what they typed: "https://" where they gave no scheme, and
 * nothing after the host. Null when it is not an address.
 */
export function doorwayAddress(typed: string): string | null {
  const text = typed.trim();
  const address = /^[a-z][a-z\d+.-]*:\/\//i.test(text) ? text : `https://${text}`;
  if (!URL.canParse(address)) return null;
  const { protocol, origin } = new URL(address);
  return protocol === 'https:' || protocol === 'http:' ? origin : null;
}

/** An address as a person reads it. "http://" stays, because it matters. */
function shortAddress(url: string): string {
  return url.replace(/^https:\/\//, '').replace(/\/$/, '');
}

/** The name people know a doorway by, as the list of doorways to choose from gives it. */
function doorwayName(url: string): string {
  return URL.canParse(url) ? gatewayDomain(new URL(url).host) : shortAddress(url);
}

/** How a change ended. */
interface Outcome {
  text: string;
  tone: 'done' | 'caution' | 'problem';
}

/** Other doorways: the ones this one was told to look up, and the ones it knows. */
@Component({
  selector: 'app-federation-tab',
  imports: [ReadNoticeComponent, WriteAccessNoticeComponent],
  providers: [WriteAccess],
  template: `
    @if (outcome()?.tone !== 'problem') {
      <app-write-access-notice />
    }
    <section>
      <h2 #lookups tabindex="-1">Doorways this one looks up</h2>
      <p class="lead">
        Changes to this list last until this doorway restarts. "Found" is from the last time one of
        them answered, so it can be out of date.
      </p>

      @if (access.offered()) {
        <form class="fields" novalidate (submit)="$event.preventDefault(); addPeer(typed)">
          <label class="field field--wide">
            Doorway address
            <input
              #typed
              type="url"
              autocapitalize="none"
              autocomplete="off"
              placeholder="doorway.example.org"
              aria-describedby="peer-problem"
              [attr.aria-invalid]="notAnAddress()"
              (input)="notAnAddress.set(false)"
              data-testid="federation-peer-url"
            />
          </label>
          <button
            type="submit"
            class="primary"
            [attr.aria-disabled]="addingPeer() || null"
            data-testid="federation-add-peer"
          >
            {{ addingPeer() ? 'Adding…' : 'Add this doorway' }}
          </button>
          @if (peers.value()?.length) {
            <button
              type="button"
              (click)="checkPeers()"
              [attr.aria-disabled]="checking() || null"
              data-testid="federation-refresh"
            >
              {{ checking() ? 'Looking…' : 'Look them up now' }}
            </button>
          }
        </form>
        <div id="peer-problem" role="alert">
          @if (notAnAddress()) {
            <p class="problem">Enter a web address, such as doorway.example.org.</p>
          }
        </div>
      }
      <div role="status" data-testid="federation-outcome">
        @if (outcome(); as said) {
          <p class="outcome" [class]="'outcome--' + said.tone">{{ said.text }}</p>
        }
      </div>

      <app-read-notice
        [read]="peers"
        what="the doorways this one looks up"
        [empty]="peers.value()?.length === 0"
        emptyText="This doorway has not been told to look up any other."
      />
      @if (peers.value()?.length) {
        <table>
          <caption class="sr-only">Doorways this one looks up</caption>
          <thead>
            <tr>
              <th scope="col">Doorway</th>
              <th scope="col">Result of the last look-up</th>
              @if (access.offered()) {
                <th scope="col"><span class="sr-only">Change</span></th>
              }
            </tr>
          </thead>
          <tbody>
            @for (peer of peers.value(); track peer.url) {
              <tr>
                <th scope="row">
                  {{ doorwayName(peer.url) }}
                  @if (shortAddress(peer.url) !== doorwayName(peer.url)) {
                    <span class="address">at {{ shortAddress(peer.url) }}</span>
                  }
                </th>
                <td data-label="Last look-up">
                  {{ peer.foundAtLastCheck ? 'Found' : 'Not found' }}
                </td>
                @if (access.offered()) {
                  <td class="act">
                    <button
                      type="button"
                      class="danger"
                      [attr.aria-label]="'Remove ' + shortAddress(peer.url)"
                      (click)="removePeer(peer.url, lookups)"
                      [attr.aria-disabled]="removingPeer() === peer.url || null"
                    >
                      {{ removingPeer() === peer.url ? 'Removing…' : 'Remove' }}
                    </button>
                  </td>
                }
              </tr>
            }
          </tbody>
        </table>
      }
    </section>

    <section>
      <h2>Doorways this one knows</h2>
      <p class="lead">
        Doorways that registered with the network or were found by looking them up. Being listed
        does not mean that one is answering now.
      </p>
      <app-read-notice
        [read]="doorways"
        what="the doorways this one knows"
        [empty]="doorways.value()?.length === 0"
        emptyText="This doorway knows no others yet."
      />
      <ul class="doorways">
        @for (doorway of doorways.value(); track doorway.id) {
          <li>
            <h3>{{ doorwayName(doorway.url) }}</h3>
            @if (doorway.isSelf) {
              <p class="here">This doorway</p>
            }
            @if (doorway.region) {
              <p>{{ doorway.region }}</p>
            }
            @if (doorway.capabilities.length > 0) {
              <p>Offers {{ services(doorway.capabilities) }}</p>
            }
            <details>
              <summary>Technical details</summary>
              <p>{{ doorway.url }}</p>
              <p>{{ doorway.id }}</p>
            </details>
          </li>
        }
      </ul>
    </section>
  `,
  styleUrls: ['./tab-blocks.css', './federation-tab.component.css'],
})
export class FederationTabComponent implements DashboardTab {
  private readonly admin = inject(DoorwayAdminService);
  private readonly confirmDialog = inject(ConfirmDialogService);
  protected readonly access = inject(WriteAccess);

  readonly peers = new Read<FederationPeerConfig[]>(() => this.admin.getFederationPeers());
  readonly doorways = new Read<FederatedDoorway[]>(() => this.admin.getFederationDoorways());

  readonly notAnAddress = signal(false);
  readonly addingPeer = signal(false);
  readonly removingPeer = signal<string | null>(null);
  readonly checking = signal(false);
  /** How the last change ended. It stays until the next one starts. */
  readonly outcome = signal<Outcome | null>(null);

  protected readonly shortAddress = shortAddress;
  protected readonly doorwayName = doorwayName;

  refresh(options?: ReadOptions): Promise<boolean> {
    if (options?.asked) this.outcome.set(null);
    return anyAnswered([this.access.load(options), this.rereadDoorways(options)]);
  }

  protected services(names: string[]): string {
    return names.map(name => SERVICES[name] ?? name).join(', ');
  }

  async addPeer(field: HTMLInputElement): Promise<void> {
    if (this.addingPeer()) return;
    this.outcome.set(null);
    const url = doorwayAddress(field.value);
    this.notAnAddress.set(!url);
    if (!url) {
      field.focus();
      return;
    }
    const name = shortAddress(url);
    const yes = await this.confirmDialog.confirm({
      title: `Add ${name}?`,
      text: 'This doorway asks it which doorways it knows, now and from time to time. This lasts until this doorway restarts.',
      action: 'Add',
    });
    if (!yes) return;

    this.addingPeer.set(true);
    const result = this.access.heed(await this.admin.addFederationPeer(url));
    if (result.kind === 'done') {
      field.value = '';
      // Adding one leaves the others as not found until all of them are looked up again.
      await this.admin.refreshFederationPeers();
      await this.rereadDoorways();
    }
    this.addingPeer.set(false);
    const answered = this.peers.value()?.find(peer => peer.url === url)?.foundAtLastCheck;
    this.say(
      result,
      `add ${name}`,
      answered === false
        ? {
            text: `${name} is added, but not found. Check the address, or look it up again later.`,
            tone: 'caution',
          }
        : { text: `${name} is added.`, tone: 'done' }
    );
  }

  /** `heading` takes the focus when the row that had it is gone. */
  async removePeer(url: string, heading: HTMLElement): Promise<void> {
    if (this.removingPeer()) return;
    const name = shortAddress(url);
    const yes = await this.confirmDialog.confirm({
      title: `Remove ${name}?`,
      text: 'This takes it off this list. If it is registered with the network, this doorway still finds it and looks it up. One that is named in its settings comes back here when this doorway restarts.',
      action: 'Remove',
      danger: true,
    });
    if (!yes) return;

    this.outcome.set(null);
    this.removingPeer.set(url);
    const result = this.access.heed(await this.admin.removeFederationPeer(url));
    this.removingPeer.set(null);
    this.say(result, `remove ${name}`, { text: `${name} is off this list.`, tone: 'done' });
    if (result.kind === 'done') {
      await this.rereadDoorways();
      heading.focus();
    }
  }

  async checkPeers(): Promise<void> {
    if (this.checking()) return;
    this.outcome.set(null);
    this.checking.set(true);
    const result = this.access.heed(await this.admin.refreshFederationPeers());
    if (result.kind === 'done') await this.rereadDoorways();
    this.checking.set(false);
    const peers = this.peers.value() ?? [];
    const found = peers.filter(peer => peer.foundAtLastCheck).length;
    // "On record": when none of them answers, the doorway keeps what it found before.
    this.say(result, 'look these doorways up', {
      text: `Asked them again. ${found} of ${peers.length} are on record as found.`,
      tone: 'done',
    });
  }

  private say(result: WriteResult, act: string, done: Outcome): void {
    this.outcome.set(
      result.kind === 'done' ? done : { text: writeProblem(result, act), tone: 'problem' }
    );
  }

  private rereadDoorways(options?: ReadOptions): Promise<boolean> {
    return anyAnswered([this.peers.load(options), this.doorways.load(options)]);
  }
}
