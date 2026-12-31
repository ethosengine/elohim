import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, provideRouter } from '@angular/router';

import { of } from 'rxjs';

import { ContentEditorPageComponent } from './content-editor-page.component';

describe('ContentEditorPageComponent', () => {
  it('says editing is not built, offers nothing to type or save, and leads back to the record', () => {
    TestBed.configureTestingModule({
      imports: [ContentEditorPageComponent],
      providers: [
        provideRouter([]),
        { provide: ActivatedRoute, useValue: { params: of({ resourceId: 'trust-basics' }) } },
      ],
    });
    const fixture = TestBed.createComponent(ContentEditorPageComponent);
    fixture.detectChanges();
    const page: HTMLElement = fixture.nativeElement;

    expect(page.textContent).toContain('Editing is not built yet');
    expect(page.querySelector('input, textarea, button, [contenteditable]')).toBeNull();
    expect(page.querySelector('[data-testid="editor-back-to-record"]')?.getAttribute('href')).toBe(
      '/epr/trust-basics'
    );
  });
});
