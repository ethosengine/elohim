import 'elohim-core/register';

import { Component, inject, signal, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';

import { NativeBackend } from '@app/elohim/services/backends/native-backend';
import { ElohimBackendCatalog, type ElohimBackendType } from '@app/elohim/services/elohim-backend';
import { ElohimPresenceService } from '@app/elohim/services/elohim-presence.service';
import { AuthService } from '@app/imagodei/services/auth.service';

type TestResult = 'answers' | 'practice' | 'silent';

/** Which backend answers for the elohim in this browser, and whether it is there. */
@Component({
  selector: 'app-doorway-elohim-config',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './doorway-elohim-config.component.html',
  styleUrl: '../../../imagodei/components/identity-page.css',
})
export class DoorwayElohimConfigComponent {
  private readonly auth = inject(AuthService);
  private readonly catalog = inject(ElohimBackendCatalog);

  readonly options: readonly { type: ElohimBackendType; name: string; description: string }[] = [
    {
      type: 'mock',
      name: 'Practice answers',
      description: 'made up by this page, for trying things out',
    },
    { type: 'native', name: 'This doorway', description: 'real answers, when it runs an agent' },
  ];

  readonly selected = signal<ElohimBackendType>(
    (this.catalog.getPreferredId() as ElohimBackendType) ?? 'mock'
  );
  /** Held in memory only, by this page and by the backend that sends it. */
  readonly apiKey = signal('');
  readonly testing = signal(false);
  readonly result = signal<TestResult | null>(null);
  readonly cost = toSignal(inject(ElohimPresenceService).cost$, { initialValue: null });

  select(type: ElohimBackendType): void {
    if (type === 'native' && !this.catalog.get('native')) {
      this.catalog.register(new NativeBackend(() => this.auth.token()));
    }
    this.selected.set(type);
    this.result.set(null);
    this.catalog.setPreferred(type);
  }

  onApiKeyInput(event: Event): void {
    this.useKey((event.target as HTMLInputElement).value);
  }

  clearApiKey(): void {
    this.useKey('');
    this.result.set(null);
  }

  /**
   * Ask the backend that was chosen. The catalog would quietly hand back the practice
   * one when the chosen one is missing, and that must not read as success.
   */
  async test(): Promise<void> {
    const type = this.selected();
    this.result.set(null);
    if (type === 'mock') {
      this.result.set('practice');
      return;
    }
    this.testing.set(true);
    try {
      this.result.set((await this.catalog.get(type)?.isAvailable()) ? 'answers' : 'silent');
    } catch {
      this.result.set('silent');
    } finally {
      this.testing.set(false);
    }
  }

  private useKey(key: string): void {
    this.apiKey.set(key);
    const native = this.catalog.get('native');
    if (native instanceof NativeBackend) native.byokApiKey = key || null;
  }
}
