import { beforeEach, describe, it, expect } from 'vitest';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { ContentNode, ContentMetadata } from '@app/lamad/models/content-node.model';
import { StoryCardComponent } from './story-card.component';

const MOCK_STORY: ContentNode = {
  id: 'story-test-001',
  contentType: 'work-story',
  title: 'Fix the kitchen faucet',
  description: '',
  content: '',
  contentFormat: 'markdown',
  tags: ['plumbing', 'home'],
  relatedNodeIds: [],
  metadata: {
    projectId: 'proj-001',
    status: 'backlog',
    visibility: 'exchange',
    priority: 'high',
    storyPoints: 3,
    attestationGates: ['path-plumbing-basics'],
  } as unknown as ContentMetadata,
  createdAt: new Date().toISOString(),
  updatedAt: new Date().toISOString(),
};

describe('StoryCardComponent', () => {
  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        {
          provide: SignedInPersonService,
          useValue: {
            person: signal({ humanId: 'human-ada', agentPubKey: null, displayName: 'Ada' }),
          },
        },
      ],
    });
  });

  it('never shows the id of the person it was given to', () => {
    const fixture = TestBed.createComponent(StoryCardComponent);
    const givenTo = (assigneeId: string) => {
      fixture.componentRef.setInput('story', {
        ...MOCK_STORY,
        metadata: { ...MOCK_STORY.metadata, assigneeId },
      });
      fixture.detectChanges();
      return (fixture.nativeElement as HTMLElement).textContent;
    };
    expect(givenTo('human-ada')).toContain('Given to you');
    expect(givenTo('human-eve-firstwoman')).toContain('Given to someone else');
    expect(givenTo('human-eve-firstwoman')).not.toContain('human-eve');
  });

  it('creates', () => {
    const fixture = TestBed.createComponent(StoryCardComponent);
    fixture.componentRef.setInput('story', MOCK_STORY);
    expect(fixture.componentInstance).toBeTruthy();
  });

  it('shows attestation badge when gates are present', () => {
    const fixture = TestBed.createComponent(StoryCardComponent);
    fixture.componentRef.setInput('story', MOCK_STORY);
    fixture.detectChanges();
    const el: HTMLElement = fixture.nativeElement;
    expect(el.querySelector('[data-testid="badge-attestation"]')).toBeTruthy();
  });

  it('shows exchange badge when visibility is exchange', () => {
    const fixture = TestBed.createComponent(StoryCardComponent);
    fixture.componentRef.setInput('story', MOCK_STORY);
    fixture.detectChanges();
    const el: HTMLElement = fixture.nativeElement;
    expect(el.querySelector('[data-testid="badge-exchange"]')).toBeTruthy();
  });

  it('does not show cadence badge when no cadence', () => {
    const fixture = TestBed.createComponent(StoryCardComponent);
    fixture.componentRef.setInput('story', MOCK_STORY);
    fixture.detectChanges();
    const el: HTMLElement = fixture.nativeElement;
    expect(el.querySelector('[data-testid="badge-cadence"]')).toBeFalsy();
  });
});
