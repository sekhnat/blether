// Find in the buffer (Ctrl+F): the matches among its loaded lines, and where they are in the
// rendered timeline, to highlight in place (the CSS Custom Highlight API, so the message
// markup is untouched).

import { plain } from './format';
import type { LineView } from './types';

/** One occurrence: the `nth` (from 0) in its line's message. */
export interface FindHit {
  lineId: number;
  nth: number;
}

/** Where `query` occurs in `text`, ignoring case, without overlaps. */
export function occurrences(text: string, query: string): number[] {
  if (!query) return [];
  let hay = text.toLowerCase();
  let needle = query.toLowerCase();
  // Lower case can change a string's length (İ): then only the exact case is found.
  if (hay.length !== text.length || needle.length !== query.length) [hay, needle] = [text, query];
  const at: number[] = [];
  for (let i = hay.indexOf(needle); i >= 0; i = hay.indexOf(needle, i + needle.length)) at.push(i);
  return at;
}

/** Every occurrence in the messages of `lines`, oldest first. Events (joins, parts…) are not
 *  searched, nor lines hidden by WeeChat's filters unless they are shown. */
export function findHits(lines: readonly LineView[], query: string, opts: { showFiltered: boolean }): FindHit[] {
  const q = query.trim();
  if (!q) return [];
  const hits: FindHit[] = [];
  for (const l of lines) {
    if (l.event || (!l.displayed && !opts.showFiltered)) continue;
    const n = occurrences(plain(l.message), q).length;
    for (let nth = 0; nth < n; nth++) hits.push({ lineId: l.id, nth });
  }
  return hits;
}

/** The text of a rendered message, as nodes: what a reader sees of it, without buttons (an
 *  action's nick), previews or hidden marks. */
function textNodes(root: Element): Text[] {
  const nodes: Text[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (n) =>
      n.parentElement?.closest('button, [aria-hidden="true"], .embeds, .embed, .katex-mathml') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
  });
  for (let n = walker.nextNode(); n; n = walker.nextNode()) nodes.push(n as Text);
  return nodes;
}

/** The occurrences of `query` in a rendered message, as ranges (one may cross elements: a
 *  word half bold). */
export function textRanges(root: Element, query: string): Range[] {
  const q = query.trim();
  const nodes = textNodes(root);
  const text = nodes.map((n) => n.data).join('');
  const starts = occurrences(text, q);
  if (!starts.length) return [];
  // Each node's offset in the joined text, to turn positions back into (node, offset).
  const offsets: number[] = [];
  let sum = 0;
  for (const n of nodes) {
    offsets.push(sum);
    sum += n.data.length;
  }
  const point = (pos: number, end: boolean): [Text, number] => {
    let i = nodes.length - 1;
    // An end at a node's start belongs to the node before it.
    while (i > 0 && (end ? offsets[i] >= pos : offsets[i] > pos)) i--;
    return [nodes[i], pos - offsets[i]];
  };
  return starts.map((s) => {
    const r = document.createRange();
    r.setStart(...point(s, false));
    r.setEnd(...point(s + q.length, true));
    return r;
  });
}
