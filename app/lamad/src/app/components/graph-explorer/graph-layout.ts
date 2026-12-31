import { hierarchy, tree } from 'd3';

/** How much of something has been read, or that it is held. Each is drawn as its own shape. */
export type MapMark = 'unread' | 'part-read' | 'read' | 'held';

/** One thing on the map: the path itself, a chapter, a lesson or a step. */
export interface MapNode {
  key: string;
  kind: 'path' | 'chapter' | 'lesson' | 'step';
  name: string;
  description?: string;
  /** "12 steps, 3 read" for a group; empty for a step. */
  facts: string;
  mark: MapMark;
  /** What it holds. Empty for a step. */
  children: MapNode[];
  /** For a step: its place in the path and its record's id. */
  stepIndex?: number;
  contentId?: string;
}

export interface PlacedNode {
  node: MapNode;
  x: number;
  y: number;
  /** The name, in as many lines as it takes, two at most. */
  lines: string[];
}

export interface PlacedMap {
  nodes: PlacedNode[];
  /** Curves from each group to what it holds. */
  links: { key: string; d: string }[];
  width: number;
  height: number;
}

const COLUMN = 300;
const ROW = 56;
const LINE_CHARS = 30;
/** Room for the mark at the left edge and the last column's names at the right. */
const MARGIN = 24;

/**
 * Lay the map out as a tree read from left to right, one row to a name. Rows and columns
 * are wide enough for the names, so nothing overlaps however much is open.
 */
export function placeMap(root: MapNode, isOpen: (node: MapNode) => boolean): PlacedMap {
  const shown = hierarchy(root, node => (isOpen(node) ? node.children : []));
  const placed = tree<MapNode>()
    .nodeSize([ROW, COLUMN])
    .separation(() => 1)(shown);

  const all = placed.descendants();
  const top = Math.min(...all.map(n => n.x));
  const at = (n: { x: number; y: number }): { x: number; y: number } => ({
    x: n.y + MARGIN,
    y: n.x - top + ROW / 2,
  });

  return {
    nodes: all.map(n => ({ node: n.data, ...at(n), lines: nameLines(n.data.name) })),
    links: placed.links().map(({ source, target }) => {
      const from = at(source);
      const to = at(target);
      const start = from.x + nameWidth(source.data.name);
      const middle = (start + to.x) / 2;
      return {
        key: target.data.key,
        d: `M${start},${from.y}C${middle},${from.y} ${middle},${to.y} ${to.x},${to.y}`,
      };
    }),
    width: Math.max(...all.map(n => at(n).x)) + COLUMN,
    height: Math.max(...all.map(n => at(n).y)) + ROW / 2,
  };
}

/** About how far a name reaches from its mark, so the lines to what it holds start after it. */
function nameWidth(name: string): number {
  const longest = Math.max(...nameLines(name).map(line => line.length));
  return Math.min(COLUMN - 50, 32 + longest * 6.5);
}

/** Break a name between words into two lines at most; a longer one ends in an ellipsis. */
export function nameLines(name: string): string[] {
  const lines = [''];
  for (const word of name.split(/\s+/)) {
    const line = lines.at(-1)!;
    if (line && line.length + word.length >= LINE_CHARS) lines.push(word);
    else lines[lines.length - 1] = line ? `${line} ${word}` : word;
  }
  const [first, second] = lines.map(line =>
    line.length > LINE_CHARS ? `${line.slice(0, LINE_CHARS - 1)}…` : line
  );
  if (lines.length <= 2) return second ? [first, second] : [first];
  return [first, `${second.replace(/…$/, '')}…`];
}
