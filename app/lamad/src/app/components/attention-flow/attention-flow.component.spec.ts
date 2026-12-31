import { ComponentFixture, TestBed } from '@angular/core/testing';
import { RouterModule } from '@angular/router';
import { of } from 'rxjs';
import { vi } from 'vitest';

import { AttentionFlowComponent } from './attention-flow.component';
import { EventService } from '@elohim/rea-runtime';
import { LAMAD_AGENT, type ILamadAgent } from '../../interfaces/agent.interface';

describe('AttentionFlowComponent', () => {
  let component: AttentionFlowComponent;
  let fixture: ComponentFixture<AttentionFlowComponent>;

  const mockEvents = [
    {
      id: 'evt-1',
      lamadEventType: 'content-view',
      contentId: 'concept-trust',
      createdAt: '2026-04-01T10:00:00Z',
    },
    {
      id: 'evt-2',
      lamadEventType: 'content-view',
      contentId: 'concept-governance',
      createdAt: '2026-04-01T11:00:00Z',
    },
    {
      id: 'evt-3',
      lamadEventType: 'content-complete',
      contentId: 'concept-trust',
      createdAt: '2026-04-01T10:15:00Z',
    },
  ];

  beforeEach(async () => {
    const mockEventService = {
      getRecentEvents: vi.fn().mockReturnValue(of(mockEvents)),
    };
    const mockAgentService = {
      getCurrentAgentId: vi.fn().mockReturnValue('agent-maya-123'),
    };

    await TestBed.configureTestingModule({
      imports: [AttentionFlowComponent, RouterModule.forRoot([])],
      providers: [
        { provide: EventService, useValue: mockEventService },
        { provide: LAMAD_AGENT, useValue: mockAgentService },
      ],
    }).compileComponents();

    fixture = TestBed.createComponent(AttentionFlowComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('creates', () => {
    expect(component).toBeTruthy();
  });

  it('loads recent attention events', () => {
    expect(component.events.length).toBe(3);
  });

  it('calculates unique content count', () => {
    expect(component.uniqueContentCount).toBe(2);
  });

  it('returns correct icon for content-view', () => {
    expect(component.getEventIcon({ lamadEventType: 'content-view' } as any)).toBe('visibility');
  });

  it('returns correct label for content-complete', () => {
    expect(component.getEventLabel({ lamadEventType: 'content-complete' } as any)).toBe(
      'Completed',
    );
  });
});
