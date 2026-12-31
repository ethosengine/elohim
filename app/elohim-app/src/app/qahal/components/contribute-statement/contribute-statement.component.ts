import 'elohim-core/register';

import { NgTemplateOutlet } from '@angular/common';
import {
  CUSTOM_ELEMENTS_SCHEMA,
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import { FormsModule } from '@angular/forms';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { GovernanceApiService } from '@elohim/service';

import { SignInStepComponent } from '../sign-in-step/sign-in-step.component';

import type { StatementView } from '@elohim/storage-client/generated';

const NOT_SAVED = 'That was not saved. Please try again.';

/**
 * What people have said about one thing, a statement at a time: agree, disagree
 * or pass, then add your own words.
 *
 * An answer counts here only once the node has kept it. Answers given before are
 * read back, so nobody is asked the same thing twice. Without a signed-in person
 * the statements can be read and the controls give way to a way to sign in.
 */
@Component({
  selector: 'app-contribute-statement',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [NgTemplateOutlet, FormsModule, SignInStepComponent],
  template: `
    @if (loading()) {
      <elohim-state-panel compact state="loading" data-testid="contribute-loading">
        <h3 slot="heading">Gathering what people have said</h3>
      </elohim-state-panel>
    } @else if (failed()) {
      <elohim-state-panel
        compact
        state="could-not-load"
        data-testid="contribute-error"
        (retry)="loadStatements()"
      >
        <h3 slot="heading">We couldn't load what people have said</h3>
      </elohim-state-panel>
    } @else if (!me.isSignedIn()) {
      @if (statements().length > 0) {
        <ul data-testid="contribute-read">
          @for (statement of statements(); track statement.id) {
            <li>{{ statement.text }}</li>
          }
        </ul>
      } @else {
        <p>Nobody has said anything yet.</p>
      }
      <app-sign-in-step [compact]="true" heading="Sign in to answer, or to add your own words" />
    } @else if (statements().length === 0) {
      <div class="stack" data-testid="contribute-empty">
        <p>Nobody has said anything yet. You can be the first.</p>
        <ng-container [ngTemplateOutlet]="contributeForm"></ng-container>
      </div>
    } @else if (currentStatement(); as statement) {
      <div class="stack" data-testid="contribute-vote">
        <div>
          <progress
            [value]="votedCount()"
            [max]="statements().length"
            aria-label="Statements you have answered"
          ></progress>
          <p class="quiet">You have answered {{ votedCount() }} of {{ statements().length }}</p>
        </div>

        <p class="statement" data-testid="statement-card" aria-live="polite">
          {{ statement.text }}
        </p>

        <div class="answers">
          @for (answer of answers; track answer.value) {
            <elohim-button
              variant="secondary"
              [attr.disabled]="isVoting() ? '' : null"
              [attr.data-testid]="'vote-' + answer.value"
              (click)="vote(answer.value)"
            >
              {{ answer.label }}
            </elohim-button>
          }
        </div>
        <ng-container [ngTemplateOutlet]="notSaved"></ng-container>
      </div>
    } @else {
      <div class="stack" data-testid="contribute-done">
        @if (submitted()) {
          <p role="status" data-testid="submit-confirmation">
            Your words are in. Others can answer them now.
          </p>
        } @else {
          <p>You have answered everything people have said here so far.</p>
          <ng-container [ngTemplateOutlet]="contributeForm"></ng-container>
        }
      </div>
    }

    <ng-template #contributeForm>
      <div class="form" data-testid="contribute-form">
        <label for="new-statement">Say what you think, in a sentence or two</label>
        <textarea
          id="new-statement"
          [ngModel]="newStatementText()"
          (ngModelChange)="newStatementText.set($event)"
          rows="3"
          data-testid="statement-input"
        ></textarea>
        <elohim-button
          variant="secondary"
          [attr.disabled]="!newStatementText().trim() || isSubmitting() ? '' : null"
          data-testid="submit-statement"
          (click)="submitStatement()"
        >
          {{ isSubmitting() ? 'Adding it' : 'Add your words' }}
        </elohim-button>
        <ng-container [ngTemplateOutlet]="notSaved"></ng-container>
      </div>
    </ng-template>

    <ng-template #notSaved>
      @if (problem()) {
        <p class="problem" role="alert" data-testid="not-saved">{{ problem() }}</p>
      }
    </ng-template>
  `,
  styles: `
    .stack,
    .form {
      display: grid;
      justify-items: start;
      gap: var(--el-space-sm);
    }

    p,
    ul {
      margin: 0;
    }

    ul {
      display: grid;
      gap: var(--el-space-xs);
      padding-inline-start: var(--el-space-md);
    }

    progress {
      inline-size: 16rem;
      max-inline-size: 100%;
      accent-color: var(--el-action);
    }

    .quiet {
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }

    .statement {
      box-sizing: border-box;
      inline-size: 100%;
      padding: var(--el-space-md);
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
      color: var(--el-text-strong);
      font-family: var(--el-font-body);
      font-size: 1.125rem;
      overflow-wrap: anywhere;
    }

    .answers {
      display: flex;
      flex-wrap: wrap;
      gap: var(--el-space-xs);
    }

    textarea {
      box-sizing: border-box;
      inline-size: 100%;
      padding: var(--el-space-xs);
      border: 1px solid var(--el-border-control);
      border-radius: var(--el-radius-sm);
      background: var(--el-surface);
      color: var(--el-text-strong);
      font: inherit;
      resize: vertical;
    }

    textarea:focus-visible {
      outline: 2px solid var(--el-focus-ring);
      outline-offset: 2px;
    }

    .form {
      inline-size: 100%;
    }

    .problem {
      color: var(--el-error);
    }
  `,
})
export class ContributeStatementComponent {
  /** What kind of thing it is about (e.g. 'content', 'proposal'). */
  readonly entityType = input.required<string>();

  /** The id of the thing it is about. */
  readonly entityId = input.required<string>();

  /** Emitted when the node has kept an answer or a new statement. */
  readonly contributed = output<void>();

  private readonly governanceApi = inject(GovernanceApiService);
  protected readonly me = inject(SignedInPersonService);

  readonly answers = [
    { value: 'agree', label: 'Agree' },
    { value: 'pass', label: 'Pass' },
    { value: 'disagree', label: 'Disagree' },
  ] as const;

  readonly statements = signal<StatementView[]>([]);
  /** The statements this person has answered, as the node has kept them. */
  readonly votedIds = signal<ReadonlySet<string>>(new Set());
  readonly loading = signal(true);
  readonly failed = signal(false);
  readonly isVoting = signal(false);
  readonly isSubmitting = signal(false);
  readonly submitted = signal(false);
  readonly problem = signal('');
  readonly newStatementText = signal('');

  /** The next statement to answer, or null when all have been. */
  readonly currentStatement = computed(
    () => this.statements().find(({ id }) => !this.votedIds().has(id)) ?? null
  );
  readonly votedCount = computed(
    () => this.statements().filter(({ id }) => this.votedIds().has(id)).length
  );

  constructor() {
    effect(() => {
      this.entityType();
      this.entityId();
      this.me.humanId();
      void this.loadStatements();
    });
  }

  async loadStatements(): Promise<void> {
    const [entityType, entityId, humanId] = [this.entityType(), this.entityId(), this.me.humanId()];
    const isCurrent = (): boolean => this.entityId() === entityId && this.me.humanId() === humanId;

    this.loading.set(true);
    this.failed.set(false);
    try {
      const [statements, votes] = await Promise.all([
        this.governanceApi.getStatements(entityType, entityId),
        // Without them a person may be asked again; their newest answer is the one kept.
        humanId ? this.governanceApi.getStatementVotes(entityType, entityId).catch(() => []) : [],
      ]);
      if (!isCurrent()) return;
      this.statements.set(statements);
      // Nobody is asked whether they agree with their own words.
      const own = statements.filter(statement => statement.humanId === humanId);
      const answered = votes.filter(vote => vote.humanId === humanId);
      this.votedIds.set(
        new Set([...own.map(({ id }) => id), ...answered.map(({ statementId }) => statementId)])
      );
    } catch {
      if (isCurrent()) this.failed.set(true);
    } finally {
      if (isCurrent()) this.loading.set(false);
    }
  }

  async vote(value: 'agree' | 'pass' | 'disagree'): Promise<void> {
    const humanId = this.me.humanId();
    const statement = this.currentStatement();
    if (!humanId || !statement || this.isVoting()) return;

    this.isVoting.set(true);
    this.problem.set('');
    try {
      await this.governanceApi.voteOnStatement(statement.id, { humanId, vote: value });
      this.votedIds.update(ids => new Set(ids).add(statement.id));
      this.contributed.emit();
    } catch {
      this.problem.set(NOT_SAVED);
    } finally {
      this.isVoting.set(false);
    }
  }

  async submitStatement(): Promise<void> {
    const humanId = this.me.humanId();
    const text = this.newStatementText().trim();
    if (!humanId || !text || this.isSubmitting()) return;

    this.isSubmitting.set(true);
    this.problem.set('');
    try {
      const created = await this.governanceApi.submitStatement({
        entityType: this.entityType(),
        entityId: this.entityId(),
        humanId,
        text,
      });
      this.statements.update(statements => [...statements, created]);
      this.votedIds.update(ids => new Set(ids).add(created.id));
      this.newStatementText.set('');
      this.submitted.set(true);
      this.contributed.emit();
    } catch {
      this.problem.set(NOT_SAVED);
    } finally {
      this.isSubmitting.set(false);
    }
  }
}
