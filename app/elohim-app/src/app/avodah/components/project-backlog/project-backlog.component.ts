import { Component, OnInit, inject, signal, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';
import { RouterLink, ActivatedRoute, Router } from '@angular/router';

import { ContentNode } from '@app/lamad/models/content-node.model';

import { parseWorkStoryMeta } from '../../models/work-story.model';
import { AvodahApiService } from '../../services/avodah-api.service';

@Component({
  selector: 'app-project-backlog',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink],
  template: `
    <div class="board-shell">
      <nav class="board-sidebar">
        <div class="project-name">{{ project?.title ?? 'Project' }}</div>
        <ul>
          <li>
            <a [routerLink]="['../board']" data-testid="nav-board">
              <elohim-icon name="view_kanban"></elohim-icon>
              Board
            </a>
          </li>
          <li class="active">
            <elohim-icon name="format_list_bulleted"></elohim-icon>
            Backlog
          </li>
          <li>
            <a [routerLink]="['../tasks']" data-testid="nav-tasks">
              <elohim-icon name="autorenew"></elohim-icon>
              Tasks
            </a>
          </li>
        </ul>
        <a routerLink="/avodah/projects" class="new-project" data-testid="nav-projects">
          + New Project
        </a>
      </nav>
      <div class="backlog-main">
        <div class="filter-bar">
          <label for="filter-status" class="sr-only">Filter by status</label>
          <select
            id="filter-status"
            (change)="filterStatus($event)"
            data-testid="filter-status"
            aria-label="Filter by status"
          >
            <option value="">All Statuses</option>
            <option value="backlog">Backlog</option>
            <option value="todo">To Do</option>
            <option value="in-progress">In Progress</option>
            <option value="review">Review</option>
            <option value="done">Done</option>
          </select>
          <label for="filter-priority" class="sr-only">Filter by priority</label>
          <select
            id="filter-priority"
            (change)="filterPriority($event)"
            data-testid="filter-priority"
            aria-label="Filter by priority"
          >
            <option value="">All Priorities</option>
            <option value="urgent">Urgent</option>
            <option value="high">High</option>
            <option value="medium">Medium</option>
            <option value="low">Low</option>
          </select>
          @if (addingStory) {
            <input
              class="inline-title-input"
              placeholder="Story title…"
              data-testid="new-story-input"
              (keydown.enter)="submitNewStory($event)"
              (keydown.escape)="addingStory = false"
              (blur)="addingStory = false"
            />
          } @else {
            <button class="btn-new" data-testid="btn-new-story" (click)="addingStory = true">
              + New Story
            </button>
          }
        </div>
        <table class="backlog-table">
          <thead>
            <tr>
              <th>Title</th>
              <th>Status</th>
              <th>Priority</th>
              <th>Points</th>
              <th>Cadence</th>
              <th>Visibility</th>
            </tr>
          </thead>
          <tbody>
            @for (story of filteredStories(); track story.id) {
              <tr
                data-testid="backlog-row"
                class="clickable-row"
                (click)="openStory(story)"
                (keydown.enter)="openStory(story)"
                tabindex="0"
                role="button"
              >
                <td class="title-cell">{{ story.title }}</td>
                <td>
                  <span class="status-badge status-{{ storyMeta(story).status }}">
                    {{ storyMeta(story).status }}
                  </span>
                </td>
                <td>
                  <span class="priority-badge priority-{{ storyMeta(story).priority }}">
                    {{ storyMeta(story).priority }}
                  </span>
                </td>
                <td class="points-cell">
                  @if (storyMeta(story).storyPoints !== undefined) {
                    {{ storyMeta(story).storyPoints }}pt
                  } @else {
                    —
                  }
                </td>
                <td class="cadence-cell">
                  @if (storyMeta(story).cadence) {
                    <span class="cadence-badge">{{ storyMeta(story).cadence!.interval }}</span>
                  } @else {
                    —
                  }
                </td>
                <td>
                  <span class="vis-badge vis-{{ storyMeta(story).visibility }}">
                    {{ storyMeta(story).visibility }}
                  </span>
                </td>
              </tr>
            }
            @if (filteredStories().length === 0) {
              <tr>
                <td colspan="6" class="empty">No stories match the current filters.</td>
              </tr>
            }
          </tbody>
        </table>
      </div>
    </div>
  `,
  styles: [
    `
      :host {
        display: flex;
        flex: 1;
      }
      .board-shell {
        display: flex;
        flex: 1;
        min-width: 0;
      }
      .board-sidebar {
        width: 200px;
        flex-shrink: 0;
        background: rgba(20, 20, 36, 0.95);
        border-right: 1px solid rgba(99, 102, 241, 0.12);
        display: flex;
        flex-direction: column;
        padding: 1rem 0;
      }
      .project-name {
        padding: 0 1rem 1rem;
        border-bottom: 1px solid rgba(99, 102, 241, 0.12);
        font-weight: 600;
        font-size: 0.9rem;
      }
      ul {
        list-style: none;
        padding: 0;
        margin: 0.5rem 0 0;
        flex: 1;
      }
      li {
        padding: 0.6rem 1rem;
        font-size: 0.85rem;
        cursor: pointer;
        border-radius: 0 6px 6px 0;
        margin-right: 0.5rem;
      }
      li.active {
        background: var(--lamad-accent-primary, #6366f1);
        color: var(--el-on-action);
      }
      li a {
        color: var(--lamad-text-secondary, #e2e8f0);
        text-decoration: none;
        display: block;
      }
      li:not(.active):hover {
        background: rgba(99, 102, 241, 0.1);
      }
      .new-project {
        padding: 0.75rem 1rem;
        font-size: 0.8rem;
        color: var(--lamad-accent-primary, #6366f1);
        text-decoration: none;
      }
      .backlog-main {
        flex: 1;
        overflow-y: auto;
        padding: 1rem 1.5rem;
      }
      .filter-bar {
        display: flex;
        gap: 0.75rem;
        align-items: center;
        margin-bottom: 1rem;
      }
      select {
        background: rgba(15, 15, 26, 0.8);
        border: 1px solid rgba(99, 102, 241, 0.25);
        color: var(--lamad-text-secondary, #e2e8f0);
        border-radius: 6px;
        padding: 0.4rem 0.75rem;
        font-size: 0.8rem;
        cursor: pointer;
      }
      .btn-new {
        margin-left: auto;
        background: var(--lamad-accent-primary, #6366f1);
        color: var(--el-on-action);
        border: none;
        border-radius: 6px;
        padding: 0.4rem 1rem;
        font-size: 0.8rem;
        cursor: pointer;
      }
      .btn-new:hover {
        opacity: 0.9;
      }
      .backlog-table {
        width: 100%;
        border-collapse: collapse;
        font-size: 0.85rem;
      }
      .backlog-table th {
        text-align: left;
        padding: 0.5rem 0.75rem;
        color: var(--lamad-text-muted, #64748b);
        font-weight: 500;
        border-bottom: 1px solid rgba(99, 102, 241, 0.12);
        font-size: 0.75rem;
        text-transform: uppercase;
        letter-spacing: 0.04em;
      }
      .backlog-table td {
        padding: 0.6rem 0.75rem;
        border-bottom: 1px solid rgba(99, 102, 241, 0.06);
        color: var(--lamad-text-secondary, #e2e8f0);
        vertical-align: middle;
      }
      .backlog-table tr:hover td {
        background: rgba(99, 102, 241, 0.04);
      }
      .title-cell {
        font-weight: 500;
      }
      .points-cell,
      .cadence-cell {
        color: var(--lamad-text-muted, #64748b);
        font-size: 0.8rem;
      }
      .empty {
        text-align: center;
        color: var(--lamad-text-muted, #64748b);
        padding: 2rem !important;
      }
      .status-badge,
      .priority-badge,
      .cadence-badge,
      .vis-badge {
        font-size: 0.7rem;
        padding: 0.15rem 0.5rem;
        border-radius: 999px;
        font-weight: 500;
      }
      .status-backlog {
        background: rgba(100, 116, 139, 0.15);
        color: #94a3b8;
      }
      .status-todo {
        background: rgba(99, 102, 241, 0.15);
        color: #818cf8;
      }
      .status-in-progress {
        background: rgba(245, 158, 11, 0.15);
        color: #fbbf24;
      }
      .status-review {
        background: rgba(139, 92, 246, 0.15);
        color: #a78bfa;
      }
      .status-done {
        background: rgba(16, 185, 129, 0.15);
        color: #34d399;
      }
      .priority-urgent {
        background: rgba(239, 68, 68, 0.15);
        color: #f87171;
      }
      .priority-high {
        background: rgba(245, 158, 11, 0.15);
        color: #fbbf24;
      }
      .priority-medium {
        background: rgba(99, 102, 241, 0.15);
        color: #818cf8;
      }
      .priority-low {
        background: rgba(71, 85, 105, 0.15);
        color: #94a3b8;
      }
      .cadence-badge {
        background: rgba(16, 185, 129, 0.15);
        color: #34d399;
      }
      .vis-private {
        background: rgba(71, 85, 105, 0.15);
        color: #94a3b8;
      }
      .vis-community {
        background: rgba(59, 130, 246, 0.15);
        color: #60a5fa;
      }
      .vis-exchange {
        background: rgba(245, 158, 11, 0.15);
        color: #fbbf24;
      }
      .inline-title-input {
        background: rgba(15, 15, 26, 0.8);
        border: 1px solid var(--lamad-accent-primary, #6366f1);
        border-radius: 6px;
        padding: 0.4rem 0.75rem;
        font-size: 0.8rem;
        color: var(--lamad-text-secondary, #e2e8f0);
        outline: none;
        min-width: 200px;
      }
      .clickable-row {
        cursor: pointer;
      }
      .clickable-row:hover td {
        background: rgba(99, 102, 241, 0.06);
      }
    `,
  ],
})
export class ProjectBacklogComponent implements OnInit {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly api = inject(AvodahApiService);

  addingStory = false;
  projectId = '';
  project: ContentNode | null = null;
  stories: ContentNode[] = [];

  readonly activeStatusFilter = signal<string>('');
  readonly activePriorityFilter = signal<string>('');

  ngOnInit(): void {
    void this.load();
  }

  private async load(): Promise<void> {
    this.projectId = this.route.snapshot.params['id'] as string;
    const projects = await this.api.getProjects();
    this.project = projects.find(p => p.id === this.projectId) ?? null;
    this.stories = await this.api.getStoriesForProject(this.projectId);
  }

  storyMeta(story: ContentNode) {
    return parseWorkStoryMeta(story.metadata);
  }

  filteredStories(): ContentNode[] {
    return this.stories.filter(s => {
      const meta = this.storyMeta(s);
      const statusOk = !this.activeStatusFilter() || meta.status === this.activeStatusFilter();
      const priorityOk =
        !this.activePriorityFilter() || meta.priority === this.activePriorityFilter();
      return statusOk && priorityOk;
    });
  }

  filterStatus(event: Event): void {
    this.activeStatusFilter.set((event.target as HTMLSelectElement).value);
  }

  filterPriority(event: Event): void {
    this.activePriorityFilter.set((event.target as HTMLSelectElement).value);
  }

  async submitNewStory(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const title = input.value.trim();
    if (!title) return;
    const newStory = await this.api.createStory(this.projectId, title, 'backlog');
    this.stories = [...this.stories, newStory];
    this.addingStory = false;
  }

  openStory(story: ContentNode): void {
    void this.router.navigate(['/avodah/projects', this.projectId, 'stories', story.id]);
  }
}
