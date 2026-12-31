import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';

import { provideQuietEprCards } from '@app/testing/mocks/epr-cards';

import { VisionComponent } from './vision.component';

describe('VisionComponent', () => {
  let component: VisionComponent;
  let fixture: ComponentFixture<VisionComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [VisionComponent],
      providers: [provideHttpClient(), provideHttpClientTesting(), provideQuietEprCards()],
    }).compileComponents();

    fixture = TestBed.createComponent(VisionComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  it('should render the "what is already here" heading', () => {
    const compiled = fixture.nativeElement;
    const heading = compiled.querySelector('h2');
    expect(heading).toBeTruthy();
    expect(heading.textContent).toBe("What's already here");
  });

  it('should render the seven pillar glosses under the pillars testid', () => {
    const compiled = fixture.nativeElement;
    const pillars = compiled.querySelector('[data-testid="landing-pillars"]');
    expect(pillars).toBeTruthy();

    const items = pillars.querySelectorAll('dt');
    expect(items.length).toBe(7);

    const text = pillars.textContent;
    expect(text).toContain('imagodei');
    expect(text).toContain('mishpat');
    expect(text).toContain('doorway');
  });

  it('should render the six epic story cards', () => {
    const compiled = fixture.nativeElement;
    const container = compiled.querySelector('[data-testid="landing-epic-cards"]');
    expect(container).toBeTruthy();

    const cards = compiled.querySelectorAll('[data-testid="landing-epic-card"]');
    expect(cards.length).toBe(6);
    expect(component.epics.length).toBe(6);
  });
});
