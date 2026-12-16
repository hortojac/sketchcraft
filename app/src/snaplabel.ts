// The words on the snap tip ("Endpoint", "On Red Axis · From Point"…) in the person's language. inference.ts makes the
// English label; this reads it back by its parts, so the engine of inference stays as it is. Unknown text passes through.

const WORDS: Record<string, string> = {
  Endpoint: "snap.endpoint", Intersection: "snap.intersection", Midpoint: "snap.midpoint", Center: "snap.center", Origin: "snap.origin", "Guide Point": "snap.guidePoint",
  "Scan Point": "snap.scanPoint", "From Point": "snap.fromPoint", "From Points": "snap.fromPoints", "On Edge": "snap.onEdge",
  "On Guide": "snap.onGuide", "On Face": "snap.onFace", "On Ground": "snap.onGround", "Parallel to Edge": "snap.parallel",
  "Edge Extension": "snap.extension",
};
const COLORS: Record<string, string> = { Red: "snap.red", Green: "snap.green", Blue: "snap.blue" };

export function snapLabel(label: string, t: (id: string) => string): string {
  const parts = label.split(" · ");
  const one = (s: string): string => {
    if (WORDS[s]) return t(WORDS[s]);
    const m = /^On (Red|Green|Blue) Axis$/.exec(s);
    return m ? t("snap.onAxis").replace("{axis}", () => String(t(COLORS[m[1]]))) : s;
  };
  return parts.map(one).join(" · ");
}
