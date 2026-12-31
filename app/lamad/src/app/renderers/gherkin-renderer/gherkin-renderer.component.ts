import { CommonModule } from '@angular/common';
import { Component, Input, OnChanges, SimpleChanges, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

// @coverage: 97.5% (2026-02-24)

import { ContentNode } from '../../models/content-node.model';

/**
 * Parsed Gherkin step with keyword highlighting.
 */
interface GherkinStep {
  keyword: string; // Given, When, Then, And, But
  text: string;
  docString?: string;
  dataTable?: string[][];
}

/**
 * Parsed Gherkin scenario/outline.
 */
interface GherkinScenario {
  type: 'scenario' | 'scenario_outline' | 'background';
  name: string;
  tags: string[];
  steps: GherkinStep[];
  examples?: {
    name: string;
    table: string[][];
  }[];
  collapsed: boolean;
}

/**
 * Parsed Gherkin feature file structure.
 */
interface GherkinFeature {
  name: string;
  description: string;
  tags: string[];
  background?: GherkinScenario;
  scenarios: GherkinScenario[];
}

@Component({
  selector: 'app-gherkin-renderer',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule],
  template: `
    <div class="gherkin-container" [class.embedded]="embedded" *ngIf="feature">
      <header class="feature-header" *ngIf="feature.name">
        <h2 class="feature-title" *ngIf="!titleRepeats">{{ feature.name }}</h2>
        <p class="feature-description" *ngIf="feature.description && !descriptionRepeats">
          {{ feature.description }}
        </p>
        <p class="feature-stats">
          {{ feature.scenarios.length }}
          {{ feature.scenarios.length === 1 ? 'scenario' : 'scenarios' }}
          <ng-container *ngIf="totalSteps > 0">
            · {{ totalSteps }} {{ totalSteps === 1 ? 'step' : 'steps' }}
          </ng-container>
        </p>
        <ng-container
          *ngTemplateOutlet="tagsTemplate; context: { tags: feature.tags }"
        ></ng-container>
      </header>

      <section class="background-section" *ngIf="feature.background">
        <h3 class="scenario-title">
          <span class="keyword">Background</span>
          {{ feature.background.name }}
        </h3>
        <div class="steps">
          <ng-container *ngFor="let step of feature.background.steps">
            <ng-container *ngTemplateOutlet="stepTemplate; context: { step: step }"></ng-container>
          </ng-container>
        </div>
      </section>

      <section class="scenario-section" *ngFor="let scenario of feature.scenarios; let i = index">
        <h3 class="scenario-title">
          <button
            type="button"
            class="scenario-header"
            [attr.aria-expanded]="!scenario.collapsed"
            (click)="toggleScenario(i)"
          >
            <elohim-icon
              class="scenario-chevron"
              [attr.name]="scenario.collapsed ? 'chevron_right' : 'expand_more'"
            ></elohim-icon>
            <span class="scenario-name">
              <span class="keyword">{{ getScenarioKeyword(scenario.type) }}</span>
              {{ scenario.name }}
            </span>
            <span class="step-count">
              {{ scenario.steps.length }} {{ scenario.steps.length === 1 ? 'step' : 'steps' }}
            </span>
          </button>
        </h3>

        <div class="scenario-body" *ngIf="!scenario.collapsed">
          <div class="steps">
            <ng-container *ngFor="let step of scenario.steps">
              <ng-container
                *ngTemplateOutlet="stepTemplate; context: { step: step }"
              ></ng-container>
            </ng-container>
          </div>

          <div class="examples" *ngFor="let example of scenario.examples">
            <h4 class="example-title">
              <span class="keyword">Examples</span>
              {{ example.name }}
            </h4>
            <div
              class="table-wrapper"
              tabindex="0"
              role="group"
              aria-label="Examples table"
              *ngIf="example.table.length"
            >
              <table class="data-table">
                <thead>
                  <tr>
                    <th scope="col" *ngFor="let cell of example.table[0]">{{ cell }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr *ngFor="let row of example.table.slice(1)">
                    <td *ngFor="let cell of row">{{ cell }}</td>
                  </tr>
                </tbody>
              </table>
            </div>
          </div>

          <ng-container
            *ngTemplateOutlet="tagsTemplate; context: { tags: scenario.tags }"
          ></ng-container>
        </div>
      </section>

      <ng-template #tagsTemplate let-tags="tags">
        <p class="tags" *ngIf="tags.length">
          <span>Tags</span>
          <span class="tag" *ngFor="let tag of tags">{{ tag }}</span>
        </p>
      </ng-template>

      <ng-template #stepTemplate let-step="step">
        <p class="step">
          <span class="step-keyword">{{ step.keyword }}</span>
          <span class="step-text" [innerHTML]="highlightStepText(step.text)"></span>
        </p>

        <pre
          class="doc-string"
          tabindex="0"
          role="group"
          aria-label="Text for this step"
          *ngIf="step.docString"
          >{{ step.docString }}</pre
        >

        <div
          class="table-wrapper step-table"
          tabindex="0"
          role="group"
          aria-label="Table for this step"
          *ngIf="step.dataTable?.length"
        >
          <table class="data-table">
            <tbody>
              <tr *ngFor="let row of step.dataTable">
                <td *ngFor="let cell of row">{{ cell }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </ng-template>
    </div>

    <!-- Fallback for unparseable content -->
    <div class="gherkin-fallback" *ngIf="!feature && content">
      <pre
        tabindex="0"
        role="group"
        aria-label="Text of this record"
      ><code>{{ content }}</code></pre>
    </div>
  `,
  styleUrls: ['./gherkin-renderer.component.css'],
})
export class GherkinRendererComponent implements OnChanges {
  @Input() node!: ContentNode;
  /** When true, renderer adapts to fit within parent container */
  @Input() embedded = false;
  /** The page around this one already shows the record's title as its h1. */
  @Input() titleShown = false;

  feature: GherkinFeature | null = null;
  content = '';
  totalSteps = 0;

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['node'] && this.node) {
      this.content = typeof this.node.content === 'string' ? this.node.content : '';
      this.parseGherkin();
    }
  }

  /** The page has said this name already. */
  get titleRepeats(): boolean {
    return (
      (this.titleShown || this.embedded) &&
      this.feature?.name.toLowerCase() === this.node?.title?.trim().toLowerCase()
    );
  }

  /** The page's purpose line is this same description. */
  get descriptionRepeats(): boolean {
    return this.titleShown && this.feature?.description === this.node?.description?.trim();
  }

  toggleScenario(index: number): void {
    if (this.feature) {
      this.feature.scenarios[index].collapsed = !this.feature.scenarios[index].collapsed;
    }
  }

  getScenarioKeyword(type: string): string {
    switch (type) {
      case 'scenario_outline':
        return 'Scenario Outline';
      case 'background':
        return 'Background';
      default:
        return 'Scenario';
    }
  }

  highlightStepText(text: string): string {
    // Highlight <placeholders> and "strings"
    // Using possessive-like patterns to avoid backtracking
    return text
      .replaceAll(/<([^<>]*)>/g, '<span class="placeholder">&lt;$1&gt;</span>')
      .replaceAll(/"([^"]*)"/g, '<span class="string">"$1"</span>');
  }

  private parseGherkin(): void {
    if (!this.content) {
      this.feature = null;
      return;
    }

    try {
      const lines = this.content.split('\n');
      const ctx = this.createParseContext();

      for (const line of lines) {
        this.parseLine(line, ctx);
      }

      this.finalizeFeature(ctx);
    } catch {
      // Gherkin parsing failed - invalid feature syntax, render nothing
      this.feature = null;
    }
  }

  /** Create initial parsing context */
  private createParseContext(): ParseContext {
    return {
      feature: { name: '', description: '', tags: [], scenarios: [] },
      currentTags: [],
      currentScenario: null,
      currentExample: null,
      inDocString: false,
      docStringContent: [],
      inDescription: false,
      descriptionLines: [],
    };
  }

  /** Parse a single line of Gherkin */
  private parseLine(line: string, ctx: ParseContext): void {
    const trimmed = line.trim();

    // Handle doc strings first (they can contain anything)
    if (this.handleDocString(line, trimmed, ctx)) return;

    // Skip empty lines outside doc strings
    if (!trimmed) {
      ctx.inDescription = false;
      return;
    }

    // Try each line type in order
    if (this.handleTags(trimmed, ctx)) return;
    if (this.handleFeature(trimmed, ctx)) return;
    if (this.handleDescription(trimmed, ctx)) return;
    if (this.handleBackground(trimmed, ctx)) return;
    if (this.handleScenarioOutline(trimmed, ctx)) return;
    if (this.handleScenario(trimmed, ctx)) return;
    if (this.handleExamples(trimmed, ctx)) return;
    if (this.handleStep(trimmed, ctx)) return;
    this.handleDataTable(trimmed, ctx);
  }

  /** Handle doc string delimiters and content */
  private handleDocString(line: string, trimmed: string, ctx: ParseContext): boolean {
    if (trimmed.startsWith('"""') || trimmed.startsWith("'''")) {
      if (ctx.inDocString) {
        // End doc string
        if (ctx.currentScenario?.steps.length) {
          ctx.currentScenario.steps.at(-1)!.docString = ctx.docStringContent.join('\n');
        }
        ctx.docStringContent = [];
        ctx.inDocString = false;
      } else {
        ctx.inDocString = true;
      }
      return true;
    }
    if (ctx.inDocString) {
      ctx.docStringContent.push(line);
      return true;
    }
    return false;
  }

  /** Handle @tag lines */
  private handleTags(trimmed: string, ctx: ParseContext): boolean {
    if (!trimmed.startsWith('@')) return false;
    const tags = trimmed.split(/\s+/).filter(t => t.startsWith('@'));
    ctx.currentTags.push(...tags);
    return true;
  }

  /** Handle Feature: line */
  private handleFeature(trimmed: string, ctx: ParseContext): boolean {
    if (!trimmed.startsWith('Feature:')) return false;
    ctx.feature.name = trimmed.substring(8).trim();
    ctx.feature.tags = [...ctx.currentTags];
    ctx.currentTags = [];
    ctx.inDescription = true;
    return true;
  }

  /** Handle feature description lines */
  private handleDescription(trimmed: string, ctx: ParseContext): boolean {
    if (!ctx.inDescription) return false;
    if (trimmed.startsWith('Scenario') || trimmed.startsWith('Background')) return false;
    ctx.descriptionLines.push(trimmed);
    return true;
  }

  /** Handle Background: line */
  private handleBackground(trimmed: string, ctx: ParseContext): boolean {
    if (!trimmed.startsWith('Background:')) return false;
    this.finalizeDescription(ctx);
    ctx.currentScenario = {
      type: 'background',
      name: trimmed.substring(11).trim(),
      tags: [],
      steps: [],
      collapsed: false,
    };
    ctx.feature.background = ctx.currentScenario;
    return true;
  }

  /** Handle Scenario Outline: or Scenario Template: */
  private handleScenarioOutline(trimmed: string, ctx: ParseContext): boolean {
    if (!trimmed.startsWith('Scenario Outline:') && !trimmed.startsWith('Scenario Template:'))
      return false;
    this.finalizeDescription(ctx);
    this.saveCurrentScenario(ctx.feature, ctx.currentScenario);
    ctx.currentScenario = {
      type: 'scenario_outline',
      name: trimmed.replace(/^Scenario (Outline|Template):/, '').trim(),
      tags: [...ctx.currentTags],
      steps: [],
      examples: [],
      collapsed: false,
    };
    ctx.currentTags = [];
    ctx.currentExample = null;
    return true;
  }

  /** Handle Scenario: line */
  private handleScenario(trimmed: string, ctx: ParseContext): boolean {
    if (!trimmed.startsWith('Scenario:')) return false;
    this.finalizeDescription(ctx);
    this.saveCurrentScenario(ctx.feature, ctx.currentScenario);
    ctx.currentScenario = {
      type: 'scenario',
      name: trimmed.substring(9).trim(),
      tags: [...ctx.currentTags],
      steps: [],
      collapsed: false,
    };
    ctx.currentTags = [];
    ctx.currentExample = null;
    return true;
  }

  /** Handle Examples: line */
  private handleExamples(trimmed: string, ctx: ParseContext): boolean {
    if (!trimmed.startsWith('Examples:')) return false;
    ctx.currentExample = { name: trimmed.substring(9).trim(), table: [] };
    ctx.currentScenario?.examples?.push(ctx.currentExample);
    return true;
  }

  /** Handle step lines (Given/When/Then/And/But) */
  private handleStep(trimmed: string, ctx: ParseContext): boolean {
    // Use atomic grouping pattern to avoid backtracking
    const stepMatch = /^(Given|When|Then|And|But|\*)\s+(\S.*)$/.exec(trimmed);
    if (!stepMatch || !ctx.currentScenario) return false;
    ctx.currentScenario.steps.push({
      keyword: stepMatch[1] + ' ',
      text: stepMatch[2],
    });
    return true;
  }

  /** Handle data table rows */
  private handleDataTable(trimmed: string, ctx: ParseContext): void {
    if (!trimmed.startsWith('|') || !trimmed.endsWith('|')) return;
    const cells = trimmed
      .slice(1, -1)
      .split('|')
      .map(c => c.trim());
    if (ctx.currentExample) {
      ctx.currentExample.table.push(cells);
    } else if (ctx.currentScenario?.steps.length) {
      const lastStep = ctx.currentScenario.steps.at(-1);
      if (lastStep) {
        lastStep.dataTable ??= [];
        lastStep.dataTable.push(cells);
      }
    }
  }

  /** Finalize description when entering scenario/background */
  private finalizeDescription(ctx: ParseContext): void {
    ctx.inDescription = false;
    if (!ctx.feature.description && ctx.descriptionLines.length) {
      ctx.feature.description = ctx.descriptionLines.join(' ').trim();
      ctx.descriptionLines = [];
    }
  }

  /** Finalize feature after parsing all lines */
  private finalizeFeature(ctx: ParseContext): void {
    this.saveCurrentScenario(ctx.feature, ctx.currentScenario);

    if (!ctx.feature.description && ctx.descriptionLines.length) {
      ctx.feature.description = ctx.descriptionLines.join(' ').trim();
    }

    // Handle standalone scenarios without Feature: line
    if (!ctx.feature.name && ctx.feature.scenarios.length > 0) {
      ctx.feature.name = this.node?.title || ctx.feature.scenarios[0].name || 'Untitled Feature';
    }

    // Calculate total steps
    this.totalSteps = ctx.feature.scenarios.reduce((sum, s) => sum + s.steps.length, 0);
    if (ctx.feature.background) {
      this.totalSteps += ctx.feature.background.steps.length;
    }

    this.feature = ctx.feature.name || ctx.feature.scenarios.length > 0 ? ctx.feature : null;
  }

  private saveCurrentScenario(feature: GherkinFeature, scenario: GherkinScenario | null): void {
    if (scenario && scenario.type !== 'background') {
      feature.scenarios.push(scenario);
    }
  }
}

/** Internal parsing context */
interface ParseContext {
  feature: GherkinFeature;
  currentTags: string[];
  currentScenario: GherkinScenario | null;
  currentExample: { name: string; table: string[][] } | null;
  inDocString: boolean;
  docStringContent: string[];
  inDescription: boolean;
  descriptionLines: string[];
}
