/** A record that arrived without a name of its own carries an id in its place. */
const ID_AS_NAME = /^(agent:|human-|did:|uhC|collective:|epr:)/;

/** Shown for a person whose record holds no name. */
export const UNNAMED_PERSON = 'Someone without a name yet';

/** Shown for a member of a group when nothing here names them. */
export const UNNAMED_MEMBER = 'A member whose name has not arrived';

/**
 * The name to show for a person, or null when the record has none.
 *
 * The node fills `displayName` with the id when a profile has not arrived. That is
 * an address and never a name, so the caller says so in plain words.
 */
export function shownName(name: string | null | undefined, id?: string | null): string | null {
  const known = name?.trim();
  if (!known || known === id || ID_AS_NAME.test(known)) return null;
  return known;
}

/** Named people first, in the order they came; the ones without a name after them. */
export function namedFirst<T>(people: readonly T[], nameOf: (person: T) => string | null): T[] {
  return [...people].sort((a, b) => Number(nameOf(a) === null) - Number(nameOf(b) === null));
}
