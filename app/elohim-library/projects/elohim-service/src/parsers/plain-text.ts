/**
 * Plain text for the one-line fields (title, description) that cards, link previews and
 * search results print as they are. Imported pages often carry web markup in them.
 */

const NAMED_ENTITIES: Record<string, string> = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  nbsp: ' ',
  hellip: '…',
  ndash: '–',
  mdash: '—',
  lsquo: '‘',
  rsquo: '’',
  ldquo: '“',
  rdquo: '”',
};

const BLOCK_TAG = /<\/?(?:p|br|div|ul|ol|li|h[1-6]|img|blockquote)\b[^<>]*>/gi;
const INLINE_TAG = /<\/?(?:a|b|i|em|strong|span|code|sub|sup)\b[^<>]*>/gi;

function decodeOnce(text: string): string {
  return text.replace(/&(#\d{1,7}|#x[\da-f]{1,6}|[a-z]{2,8});/gi, (whole, body: string) => {
    if (!body.startsWith('#')) return NAMED_ENTITIES[body.toLowerCase()] ?? whole;
    const isHex = body[1].toLowerCase() === 'x';
    const code = Number.parseInt(body.slice(isHex ? 2 : 1), isHex ? 16 : 10);
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : whole;
  });
}

/** Decode HTML entities. Scraped pages can hold them encoded twice (`&amp;nbsp;`). */
export function decodeEntities(text: string): string {
  return decodeOnce(decodeOnce(text));
}

/** The words of a markdown or HTML fragment, on one line. */
export function toPlainText(text: string): string {
  const words = text
    .replace(/^(?:#{1,6}|>)\s+/gm, '')
    .replace(/!?\[([^[\]]*)\]\([^()\s]*\)/g, '$1')
    .replace(/<(https?:[^<>\s]+)>/g, '$1')
    .replace(BLOCK_TAG, ' ')
    .replace(INLINE_TAG, '')
    .replace(/\*\*|`/g, '')
    .replace(/(^|[\s(])\*([^\s*](?:[^*]*[^\s*])?)\*/g, '$1$2')
    .replace(/\\n\s*$/, '');
  return decodeEntities(words).replace(/\s+/g, ' ').trim();
}
