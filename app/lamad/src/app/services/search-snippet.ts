/**
 * The matched passage as a person would read it, or '' when it holds nothing to
 * read. A match can land in a record's stored data or in its list of tags; those
 * are not descriptions, and the card shows its tags already.
 */
export function readableSnippet(
  section: { title: string; snippet: string } | null | undefined,
  title: string
): string {
  if (!section || section.title === 'tags') return '';
  if (looksLikeData(section.snippet)) return '';

  const prose = section.snippet
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/(^|\s)#{1,6}\s+/g, '$1')
    .replace(/\*\*|__|`/g, '')
    .replace(/(^|[\s"'(])\*(\S[^*]*?)\*/g, '$1$2')
    .replace(/\s+/g, ' ')
    .trim();
  return prose.startsWith(title) ? prose.slice(title.length).trim() : prose;
}

function looksLikeData(text: string): boolean {
  return /^\s*[{[]\s*["{[]/.test(text) || /"\s*:\s*["[{\d]/.test(text);
}
