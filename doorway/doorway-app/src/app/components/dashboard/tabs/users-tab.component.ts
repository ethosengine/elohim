import {
  CUSTOM_ELEMENTS_SCHEMA,
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { Router, RouterLink } from '@angular/router';

import { loginRedirect } from '../../../core/guards/auth.guard';
import {
  ConfirmDialogService,
  type ConfirmQuestion,
} from '../../../core/notifications/confirm-dialog.service';
import { NotificationService } from '../../../core/notifications/notification.service';
import { Read, anyAnswered, type ReadOptions, type ReadResult } from '../../../core/read/read';
import { writeProblem, type WriteResult } from '../../../core/read/write';
import {
  permissionLevelName,
  type ListUsersParams,
  type UserDetails,
  type UserPermissionLevel,
  type UserSortField,
  type UsersResponse,
} from '../../../models/doorway.model';
import { AuthStateService } from '../../../services/auth-state.service';
import { DoorwayAdminService } from '../../../services/doorway-admin.service';
import { AddressComponent } from '../../shared/address.component';
import { figureText } from '../../shared/figure.component';
import { ReadNoticeComponent } from '../../shared/read-notice.component';
import { RecordedPipe } from '../../shared/recorded.pipe';
import { keepPlace } from '../../shared/refused-sign-in';
import type { DashboardTab } from './dashboard-tab';
import { WriteAccess, WriteAccessNoticeComponent } from './write-access';

const PAGE_SIZE = 20;
/** How long a person stops typing before the list is asked for. */
const TYPING_PAUSE_MS = 300;

/** What each permission lets a person do here, after "They will be able to". */
const PERMISSION_TEXT: Record<UserPermissionLevel, string> = {
  ADMIN: 'They will be able to manage every account on this doorway.',
  AUTHENTICATED: 'They will be able to use this doorway, and not to manage accounts.',
  PUBLIC: 'They can still sign in, but may do only what someone without an account may.',
};

const OPEN_SIGN_IN = 'This does not end a sign-in that is already open.';

const SIGN_IN_CHANGED =
  'Nothing was changed, because who is signed in here has changed. Look again, then choose.';

/** What someone is after a change of permission: "ana is now an administrator". */
const PERMISSION_NOUN: Record<UserPermissionLevel, string> = {
  ADMIN: 'an administrator',
  AUTHENTICATED: 'a member',
  PUBLIC: 'a visitor',
};

/** A limit in words. The doorway takes 0 as no limit. */
export function limitText(limit: number, unit = ''): string {
  return limit > 0 ? `${figureText(limit)} ${unit}`.trim() : 'No limit';
}

/**
 * What a person uses and may use. Until the doorway has recorded any use, the zeros it sends
 * are not measurements and only the limits are shown.
 */
export function useLines({ usage, quota }: Pick<UserDetails, 'usage' | 'quota'>) {
  const line = (label: string, used: number, limit: number, unit = '') => ({
    label,
    text: usage.lastUpdated
      ? `${`${figureText(used, 1)} ${unit}`.trim()}. Limit: ${limitText(limit, unit)}`
      : limitText(limit, unit),
  });
  return [
    line('Storage', usage.storageMb, quota.storageLimitMb, 'MB'),
    line('Requests a day', usage.projectionQueries, quota.dailyQueryLimit),
    line('Data sent a day', usage.bandwidthMb, quota.dailyBandwidthLimitMb, 'MB'),
  ];
}

/** A page of accounts, and what was asked for to get it. */
interface AccountList extends UsersResponse {
  asked: ListUsersParams;
}

/** What narrows the list. The page and the order do not change how many there are. */
const narrowing = ({ search, permissionLevel, isActive }: ListUsersParams): string =>
  JSON.stringify([search?.trim() ?? '', permissionLevel, isActive]);
const EVERYONE = narrowing({});

/** The accounts on this doorway, and what an administrator can do with one. */
@Component({
  selector: 'app-users-tab',
  imports: [
    AddressComponent,
    ReadNoticeComponent,
    RecordedPipe,
    RouterLink,
    WriteAccessNoticeComponent,
  ],
  providers: [WriteAccess],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './users-tab.component.html',
  styleUrls: ['./tab-blocks.css', '../../shared/field-marks.css', './users-tab.component.css'],
})
export class UsersTabComponent implements DashboardTab {
  private readonly admin = inject(DoorwayAdminService);
  private readonly notify = inject(NotificationService);
  private readonly confirmDialog = inject(ConfirmDialogService);
  private readonly auth = inject(AuthStateService);
  private readonly router = inject(Router);
  protected readonly access = inject(WriteAccess);

  readonly columns: readonly { field: UserSortField; label: string; testid: string }[] = [
    { field: 'identifier', label: 'Name', testid: 'identifier' },
    { field: 'permissionLevel', label: 'Permission', testid: 'permission' },
    { field: 'isActive', label: 'Status', testid: 'status' },
    { field: 'storageLimit', label: 'Storage limit', testid: 'storage' },
    { field: 'createdAt', label: 'Created', testid: 'created' },
  ];
  readonly permissionLevels: readonly UserPermissionLevel[] = ['ADMIN', 'AUTHENTICATED', 'PUBLIC'];

  readonly pageNumber = signal(1);
  readonly search = signal('');
  readonly permissionFilter = signal<UserPermissionLevel | 'all'>('all');
  readonly activeFilter = signal<boolean | 'all'>('all');
  readonly sortField = signal<UserSortField>('createdAt');
  readonly sortDir = signal<'asc' | 'desc'>('desc');

  readonly list = new Read<AccountList>(async (): Promise<ReadResult<AccountList>> => {
    const asked = this.listParams();
    const result = await this.admin.listUsers(asked);
    return result.kind === 'ok' ? { kind: 'ok', value: { ...result.value, asked } } : result;
  });

  /** What is on screen answers an earlier search or filter: the newest has no answer yet. */
  readonly earlier = computed(() => {
    const shown = this.list.value();
    return !!shown && narrowing(shown.asked) !== narrowing(this.listParams());
  });

  /** The number of accounts in the answer on screen, and whether it is of all of them. */
  readonly countText = computed(() => {
    const shown = this.list.value();
    if (!shown) return '';
    const { total, page, totalPages, asked } = shown;
    const count = `${figureText(total)} ${total === 1 ? 'account' : 'accounts'}`;
    if (this.earlier()) return `${count}, before this search or filter`;
    const everyone = narrowing(asked) === EVERYONE;
    if (total === 0) return everyone ? 'Nobody has an account here yet.' : 'No account matches.';
    const place = totalPages > 1 ? `Page ${page} of ${totalPages}, ` : '';
    const match = total === 1 ? 'matches' : 'match';
    return `${place}${count}${everyone ? '' : ` ${match}`}`;
  });

  /** Whose panel is open. */
  readonly openUserId = signal<string | null>(null);
  readonly detail = new Read<UserDetails>(() => this.admin.getUser(this.openUserId() ?? ''));
  /** How the last change ended, said inside the panel: a toast would lie under it. */
  readonly outcome = signal<{ text: string; problem: boolean } | null>(null);
  readonly changing = signal(false);
  /** The permission picked in the panel, not yet asked for. */
  readonly chosenLevel = signal<UserPermissionLevel | null>(null);

  private readonly panel = viewChild.required<ElementRef<HTMLDialogElement>>('panel');
  private readonly count = viewChild<ElementRef<HTMLElement>>('count');
  private readonly changeHeading = viewChild<ElementRef<HTMLElement>>('changeHeading');
  private readonly destroyRef = inject(DestroyRef);
  private readonly injector = inject(Injector);
  private typing: ReturnType<typeof setTimeout> | undefined;

  protected readonly permissionLevelName = permissionLevelName;
  protected readonly limitText = limitText;
  protected readonly useLines = useLines;

  constructor() {
    this.destroyRef.onDestroy(() => clearTimeout(this.typing));
  }

  refresh(options?: ReadOptions): Promise<boolean> {
    if (options?.asked) {
      this.access.forgetRefusedChange();
      this.outcome.set(null);
    }
    return anyAnswered([
      this.loadList(options),
      ...(this.openUserId() ? [this.detail.load(options)] : []),
    ]);
  }

  /**
   * Whether this is the account of the person looking, which this page does not change. So while
   * `ownAccount` is not known, no account is offered a change.
   */
  protected isMine(user: { identifier: string }): boolean {
    return user.identifier === this.ownAccount()?.identifier;
  }

  protected readonly ownAccount = this.auth.ownAccount;
  protected readonly readingOwn = signal(false);
  /** The person asked for their own account again, and it did not come. */
  protected readonly ownStillUnread = signal(false);

  protected async readOwnAccount(event: Event): Promise<void> {
    if (this.readingOwn()) return;
    const button = event.currentTarget;
    this.readingOwn.set(true);
    this.ownStillUnread.set(false);
    await this.auth.refresh();
    this.readingOwn.set(false);
    if (this.destroyRef.destroyed) return;
    if (this.auth.isAuthenticated()) {
      this.ownStillUnread.set(this.ownAccount() === null);
      keepPlace(button, () => this.changeHeading()?.nativeElement, this.injector);
      return;
    }
    void this.router.navigateByUrl(loginRedirect(this.router, this.router.url));
  }

  // ── The list ──────────────────────────────────────────────────────────────

  setPage(page: number): void {
    this.pageNumber.set(page);
    void this.loadList();
  }

  /** Go to another page of the list, and start at its top: the button pressed is far below. */
  async turnPage(page: number): Promise<void> {
    this.pageNumber.set(page);
    if (await this.loadList()) this.goToCount();
  }

  setSort(field: UserSortField): void {
    if (this.sortField() !== field) {
      this.chooseSort(field);
      return;
    }
    this.sortDir.update(direction => (direction === 'asc' ? 'desc' : 'asc'));
    this.setPage(1);
  }

  /** Sort by `field` the way round that a person expects first. */
  chooseSort(field: UserSortField): void {
    this.sortField.set(field);
    this.sortDir.set(field === 'createdAt' ? 'desc' : 'asc');
    this.setPage(1);
  }

  setSearch(term: string): void {
    clearTimeout(this.typing);
    this.typing = setTimeout(() => {
      this.search.set(term);
      this.setPage(1);
    }, TYPING_PAUSE_MS);
  }

  setPermissionFilter(level: UserPermissionLevel | 'all'): void {
    this.permissionFilter.set(level);
    this.setPage(1);
  }

  setActiveFilter(value: string): void {
    this.activeFilter.set(value === 'all' ? 'all' : value === 'true');
    this.setPage(1);
  }

  protected ariaSort(field: UserSortField): 'ascending' | 'descending' | null {
    if (this.sortField() !== field) return null;
    return this.sortDir() === 'asc' ? 'ascending' : 'descending';
  }

  private goToCount(): void {
    const count = this.count()?.nativeElement;
    count?.focus({ preventScroll: true });
    count?.scrollIntoView({ block: 'start' });
  }

  /** True when the doorway answered. */
  private async loadList(options?: ReadOptions): Promise<boolean> {
    const answered = await this.list.load(options);
    // Deleting the last person on the last page leaves that page behind.
    const last = this.list.value()?.totalPages ?? 0;
    if (last > 0 && this.pageNumber() > last) {
      this.pageNumber.set(last);
      return this.list.load(options);
    }
    return answered;
  }

  private listParams(): ListUsersParams {
    const chosen = <T>(value: T | 'all') => (value === 'all' ? undefined : value);
    return {
      page: this.pageNumber(),
      limit: PAGE_SIZE,
      search: this.search(),
      permissionLevel: chosen(this.permissionFilter()),
      isActive: chosen(this.activeFilter()),
      sortBy: this.sortField(),
      sortDir: this.sortDir(),
    };
  }

  // ── One person ────────────────────────────────────────────────────────────

  viewUser(userId: string): void {
    this.detail.forget();
    this.outcome.set(null);
    this.ownStillUnread.set(false);
    this.chosenLevel.set(null);
    this.openUserId.set(userId);
    this.panel().nativeElement.showModal();
    void this.detail.load();
  }

  /** The panel closed, by its button, by Escape or by a press beside it. */
  onPanelClosed(): void {
    this.openUserId.set(null);
    this.detail.forget();
  }

  async toggleStatus(user: UserDetails): Promise<void> {
    const name = user.identifier;
    await this.change(
      user,
      user.isActive
        ? {
            title: `Deactivate ${name}?`,
            text: `They will not be able to sign in here until you activate them again. ${OPEN_SIGN_IN}`,
            action: 'Deactivate',
            danger: true,
          }
        : {
            title: `Activate ${name}?`,
            text: 'They will be able to sign in here again.',
            action: 'Activate',
          },
      () => this.admin.updateUserStatus(user.id, !user.isActive),
      user.isActive ? `deactivate ${name}` : `activate ${name}`,
      user.isActive ? `${name} is deactivated.` : `${name} is active again.`
    );
  }

  async deleteUser(user: UserDetails): Promise<void> {
    const name = user.identifier;
    const deleted = await this.change(
      user,
      {
        title: `Delete ${name}?`,
        text: `They will no longer be able to sign in. ${OPEN_SIGN_IN} The record is kept, but the account cannot be brought back from this page.`,
        action: 'Delete',
        danger: true,
      },
      () => this.admin.deleteUser(user.id),
      `delete ${name}`,
      `${name} is deleted.`,
      true
    );
    // The row that had the focus is gone.
    if (deleted) this.goToCount();
  }

  /** Asked for only by its button: a menu that asks at every step cannot be used by keyboard. */
  async changePermission(user: UserDetails): Promise<void> {
    const level = this.chosenLevel();
    if (!level || level === user.permissionLevel) return;
    const name = user.identifier;
    const changed = await this.change(
      user,
      {
        title: `Change ${name} to ${permissionLevelName(level)}?`,
        text: PERMISSION_TEXT[level],
        action: 'Change',
        danger: level === 'ADMIN',
      },
      () => this.admin.updatePermission(user.id, level),
      `change what ${name} may do`,
      `${name} is now ${PERMISSION_NOUN[level]}. They get this the next time they sign in.`
    );
    if (changed) this.chosenLevel.set(null);
  }

  /**
   * Ask, change, say how it ended, and read again. `closes` shuts the panel once the change is
   * made. True when the doorway made the change.
   */
  private async change(
    user: UserDetails,
    question: ConfirmQuestion,
    write: () => Promise<WriteResult>,
    act: string,
    done: string,
    closes = false
  ): Promise<boolean> {
    if (this.changing()) return false;
    const signIn = this.auth.shownToken();
    if (!(await this.confirmDialog.confirm(question))) return false;
    // Another tab signed someone else in, or out, before the person agreed.
    if (signIn === null || signIn !== this.auth.shownToken()) {
      this.outcome.set({ text: SIGN_IN_CHANGED, problem: true });
      return false;
    }
    this.outcome.set(null);
    this.changing.set(true);
    const result = this.access.heed(await write());
    this.changing.set(false);
    const made = result.kind === 'done';
    if (made && closes) this.panel().nativeElement.close();
    if (made) await this.refresh();

    // A person can close the panel, or open another, before the answer comes.
    if (this.openUserId() === user.id && !(made && closes)) {
      this.outcome.set({ text: made ? done : writeProblem(result, act), problem: !made });
    } else {
      this.notify.outcome(result, act, done);
    }
    return made;
  }
}
