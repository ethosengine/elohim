import { namedFirst, shownName } from './shown-name';

describe('shownName', () => {
  it.each([
    ['agent:uhCAkQm7v1', 'agent:uhCAkQm7v1'],
    ['human-matthew-manager', 'human-matthew-manager'],
    ['uhCAkQm7v1', 'human-1'],
    ['  ', 'human-1'],
    [null, 'human-1'],
  ])('does not take the id %s for a name', (name, id) => {
    expect(shownName(name, id)).toBeNull();
  });

  it('keeps a name a person gave', () => {
    expect(shownName(' Eve Eden ', 'human-eve')).toBe('Eve Eden');
  });

  it('puts named people first and keeps their order', () => {
    const people = ['human-1', 'Susan', 'human-2', 'Adam'];
    expect(namedFirst(people, name => shownName(name))).toEqual([
      'Susan',
      'Adam',
      'human-1',
      'human-2',
    ]);
  });
});
