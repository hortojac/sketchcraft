// Which of several hits a click takes when they are the same distance away (#598): a triangle drawn flat on a grouped
// rectangle meets the ray at the same depth as the rectangle, and the ray's own order flipped between them from one
// pixel to the next, so hover flickered and a double-click entered the group or took the triangle at random.

/** Hits closer than this (a share of the distance, with a floor in metres) count as the same depth */
export const SAME_DEPTH = 1e-5;
const SAME_DEPTH_FLOOR_M = 1e-5;

export interface PickCandidate {
  /** how far along the ray */
  distance: number;
  /** a face of the open group (or loose geometry when none is open): what the person is drawing in */
  inOpen: boolean;
  /** the face's area, or Infinity for something that isn't a face */
  area: number;
}

/**
 * The index of the hit a click takes, from hits sorted nearest first: among those at the nearest depth, a face in the
 * open context before anything else, then the smallest face (the one drawn on top of the other). -1 when there are none.
 */
export function pickAmongTies(hits: readonly PickCandidate[]): number {
  if (!hits.length) return -1;
  const near = hits[0].distance;
  const tie = near + Math.max(SAME_DEPTH_FLOOR_M, Math.abs(near) * SAME_DEPTH);
  let best = 0;
  for (let i = 1; i < hits.length && hits[i].distance <= tie; i++) {
    const a = hits[i];
    const b = hits[best];
    if (a.inOpen !== b.inOpen ? a.inOpen : a.area < b.area) best = i;
  }
  return best;
}

/**
 * Whether a face nearer along the ray than a line's point hides it (#884). The slack is a sliver of the distance, so the
 * edges of the very face that is hit (equal depth, give or take rounding) stay pickable while a far side of a box is not.
 */
export function edgeHidden(edgeDistance: number, faceDistance: number): boolean {
  return edgeDistance - faceDistance > edgeDistance * 5e-4 + 1e-4;
}
