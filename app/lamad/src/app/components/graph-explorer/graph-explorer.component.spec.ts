import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, provideRouter } from '@angular/router';
import { BehaviorSubject, of, throwError } from 'rxjs';
import { vi } from 'vitest';
import { LAMAD_AGENT } from '../../interfaces/agent.interface';
import { ContentNode } from '../../models/content-node.model';
import { parsePathView } from '../../models/learning-path.model';
import { PathService } from '../../services/path.service';
import { SeoService } from '../../shared/services/seo.service';
import { GraphExplorerComponent } from './graph-explorer.component';
import { type MapNode, nameLines, placeMap } from './graph-layout';

const node = (fields: Partial<ContentNode>): ContentNode =>
  ({ title: '', contentType: 'epic', tags: [], metadata: {}, ...fields }) as ContentNode;

const path = parsePathView(
  node({
    id: 'dust',
    title: 'The Dust Path',
    contentType: 'path',
    content: {
      sections: [
        {
          id: 'one',
          title: 'Chapter One',
          sections: [
            {
              id: 'l1',
              title: 'Lesson One',
              items: [
                { ref: 'a', role: 'step', title: 'First step' },
                { ref: 'b', role: 'step', title: 'Second step' },
              ],
            },
          ],
        },
        {
          id: 'two',
          title: 'Chapter Two',
          items: [{ ref: 'c', role: 'step', title: 'Third step' }],
        },
      ],
    },
  } as unknown as Partial<ContentNode>)
);

describe('GraphExplorerComponent', () => {
  let fixture: ComponentFixture<GraphExplorerComponent>;
  let params: BehaviorSubject<Record<string, string>>;
  const paths = { getPath: vi.fn(), getContentById: vi.fn(), listPaths: vi.fn() };
  const agent = { getProgressForPath: vi.fn() };

  const page = (): HTMLElement => fixture.nativeElement;
  const names = (): (string | null)[] =>
    Array.from(page().querySelectorAll('.map-node'), n => n.getAttribute('aria-label'));
  const press = (label: string, key: string): void => {
    page()
      .querySelector(`.map-node[aria-label^="${label}"]`)!
      .dispatchEvent(new KeyboardEvent('keydown', { key }));
    fixture.detectChanges();
  };

  beforeEach(() => {
    params = new BehaviorSubject<Record<string, string>>({ fromPath: 'dust' });
    paths.getPath.mockReset().mockReturnValue(of(path));
    paths.getContentById
      .mockReset()
      .mockImplementation((id: string) =>
        of(
          id === 'b'
            ? node({ id, contentType: 'placeholder' as never, tags: ['held', 'placeholder'] })
            : node({ id, title: id })
        )
      );
    paths.listPaths
      .mockReset()
      .mockReturnValue(
        of({ paths: [{ id: 'dust', title: 'The Dust Path', stepCount: 3 }], totalCount: 1 })
      );
    agent.getProgressForPath.mockReset().mockReturnValue(of({ completedStepIndices: [0] }));

    TestBed.configureTestingModule({
      imports: [GraphExplorerComponent],
      providers: [
        provideRouter([]),
        { provide: PathService, useValue: paths },
        { provide: LAMAD_AGENT, useValue: agent },
        { provide: SeoService, useValue: { updateSeo: vi.fn() } },
        { provide: ActivatedRoute, useValue: { queryParams: params } },
      ],
    });
    fixture = TestBed.createComponent(GraphExplorerComponent);
  });

  it('asks which path to draw when the address names none', () => {
    params.next({});
    fixture.detectChanges();
    expect(paths.getPath).not.toHaveBeenCalled();
    expect(page().querySelector('elohim-card-grid a')?.getAttribute('href')).toBe(
      '/explore?fromPath=dust'
    );
  });

  it('draws the path it came from, open at the step it came from', () => {
    params.next({ fromPath: 'dust', focus: 'a', returnStep: '0' });
    fixture.detectChanges();
    expect(paths.getPath).toHaveBeenLastCalledWith('dust');
    expect(names()).toContain('First step, Read');
    expect(page().querySelector('.about')?.textContent).toContain('First step');
    expect(page().querySelector('[data-testid="graph-return-to-path"]')?.getAttribute('href')).toBe(
      '/path/dust/step/0'
    );
  });

  it('opens with the keyboard, and says what is read, partly read and held', () => {
    fixture.detectChanges();
    expect(names()).toEqual([
      'The Dust Path, 3 steps, 1 read, Partly read',
      'Chapter One, 2 steps, 1 read, Partly read',
      'Chapter Two, 1 step, Not read yet',
    ]);
    press('Chapter One', 'Enter');
    press('Lesson One', ' ');
    expect(names()).toContain('First step, Read');
    expect(names()).toContain('Second step, Not open to you yet');
  });

  it('says the same things as a list, whose steps are links', () => {
    params.next({ fromPath: 'dust', focus: 'c', view: 'overview' });
    fixture.detectChanges();
    const list = page().querySelector('.tree-list')!;
    expect(list.querySelector('button[aria-expanded="false"]')?.textContent).toContain(
      'Chapter One'
    );
    const step = list.querySelector('a')!;
    expect(step.textContent).toContain('Third step');
    expect(step.getAttribute('href')).toBe('/path/dust/step/2');
  });

  it('says when a map failed to load, and when a path is held', () => {
    paths.getPath.mockReturnValue(throwError(() => new Error('Path load failed: dust')));
    fixture.detectChanges();
    expect(page().textContent).toContain("We couldn't load this map");
    expect(page().querySelector('[data-testid="graph-retry"]')).not.toBeNull();

    paths.getPath.mockReturnValue(throwError(() => new Error('Path held at private reach: dust')));
    params.next({ fromPath: 'dust' });
    fixture.detectChanges();
    expect(page().textContent).toContain('This path is not open to you yet');
  });

  it('says when the list of paths failed to load, and when a path has no steps', () => {
    paths.listPaths.mockReturnValue(throwError(() => new Error('offline')));
    params.next({});
    fixture.detectChanges();
    expect(page().textContent).toContain("We couldn't load the learning paths");

    paths.getPath.mockReturnValue(of({ ...path, sections: [], steps: [] }));
    params.next({ fromPath: 'dust' });
    fixture.detectChanges();
    expect(page().textContent).toContain('This path has no steps yet');
  });

  it('still draws the map when what was read could not be loaded', () => {
    agent.getProgressForPath.mockReturnValue(throwError(() => new Error('offline')));
    fixture.detectChanges();
    expect(names()).toContain('Chapter One, 2 steps, Not read yet');
  });

  it('closes a chapter that was opened, and what it held', () => {
    fixture.detectChanges();
    press('Chapter One', 'Enter');
    expect(names()).toHaveLength(4);
    press('Chapter One', 'Enter');
    expect(names()).toHaveLength(3);
  });

  it('leads from a chosen step to its place in the path, and to its own page unless it is held', () => {
    params.next({ fromPath: 'dust', focus: 'a' });
    fixture.detectChanges();
    const links = (): (string | null)[] =>
      Array.from(page().querySelectorAll('.about a'), a => a.getAttribute('href'));
    expect(links()).toEqual(['/path/dust/step/0', '/epr/a']);
    press('Second step', 'Enter');
    expect(links()).toEqual(['/path/dust/step/1']);
  });

  it('leads back to the path when no step is named to go back to', () => {
    fixture.detectChanges();
    expect(page().querySelector('[data-testid="graph-return-to-path"]')?.getAttribute('href')).toBe(
      '/path/dust'
    );
  });

  it('changes from the map to the list and back', () => {
    params.next({ fromPath: 'dust', view: 'overview' });
    fixture.detectChanges();
    const show = (testId: string): void => {
      page().querySelector<HTMLElement>(`[data-testid="${testId}"]`)!.click();
      fixture.detectChanges();
    };
    show('graph-view-hierarchy');
    expect(page().querySelector('.tree-list')).toBeNull();
    expect(names()).toHaveLength(3);
    show('graph-view-overview');
    expect(page().querySelector('.tree-list')).not.toBeNull();
    expect(names()).toHaveLength(0);
  });

  it('gives every name on the map its own space, however much is open', () => {
    const leaf = (key: string): MapNode => ({
      key,
      kind: 'step',
      name: key,
      facts: '',
      mark: 'unread',
      children: [],
    });
    const root = { ...leaf('root'), children: ['a', 'b', 'c'].map(leaf) };
    root.children[0].children = ['a1', 'a2', 'a3', 'a4'].map(leaf);
    root.children[1].children = ['b1', 'b2', 'b3'].map(leaf);

    const map = placeMap(root, () => true);
    for (const one of map.nodes) {
      expect(one.y).toBeGreaterThanOrEqual(26);
      expect(one.x + 248).toBeLessThanOrEqual(map.width);
      for (const other of map.nodes) {
        if (one === other || one.x !== other.x) continue;
        expect(Math.abs(one.y - other.y)).toBeGreaterThanOrEqual(52);
      }
    }
  });

  it('keeps a long name to two lines', () => {
    expect(nameLines('Short name')).toEqual(['Short name']);
    const lines = nameLines(
      'Elohim Protocol - Digital Infrastructure for Human Flourishing: A Manifesto'
    );
    expect(lines).toHaveLength(2);
    expect(lines[1].endsWith('…')).toBe(true);
  });
});
