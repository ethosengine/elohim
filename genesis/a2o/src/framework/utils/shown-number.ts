/**
 * The whole number a page shows, or null when what it shows is not one.
 *
 * Pages group thousands ("1,234"), and a figure nobody measured reads "Not measured". Never
 * `Number(text)` here: it refuses the comma, and it reads an empty card as 0.
 */
export function shownNumber(text: string): number | null {
  return /^(\d+|\d{1,3}(,\d{3})+)$/.test(text) ? Number(text.replaceAll(',', '')) : null;
}
