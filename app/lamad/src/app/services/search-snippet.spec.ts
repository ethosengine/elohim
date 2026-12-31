import { readableSnippet } from './search-snippet';

/** Passages as the storage peer has served them. */
const read = (snippet: string, title = 'A lesson', section = 'lines 1-1'): string =>
  readableSnippet({ title: section, snippet }, title);

describe('readableSnippet', () => {
  it('shows nothing where the match landed in stored data', () => {
    expect(read('{"slug":"evolution-of-trust","entryPoint":"index.html"}')).toBe('');
    expect(read('…":"fct-m04","title":"4. The Wisdom Gap","items":[{"ref":"fct-mod…')).toBe('');
    expect(read('commons, governance, trust', 'A lesson', 'tags')).toBe('');
  });

  it('shows prose without its markup or a repeat of the title', () => {
    expect(read('### What Follows Over time: **People trust the agents.** *Really*')).toBe(
      'What Follows Over time: People trust the agents. Really'
    );
    expect(read('Story: Skeptica Imagine two villages.', 'Story: Skeptica', 'head')).toBe(
      'Imagine two villages.'
    );
  });
});
