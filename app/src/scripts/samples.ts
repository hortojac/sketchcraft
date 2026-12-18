// Scripts (#786): what "My scripts" holds the first time, one of each kind: an object with values, a SketchUp Ruby one, and
// one that reads the model instead of building.
import type { Script } from "./run";

const STAIR = `// Spiral stair. Lengths are in meters.
const steps = 14;     // [10:18]
const width = 0.95;   // [0.6:0.05:1.2]
const rise = 0.19;    // [0.15:0.005:0.22]
const turn = 24;      // [15:36]
const rail = true;

const rad = (deg) => (deg * Math.PI) / 180;
const at = (r, deg, z) => [r * Math.cos(rad(deg)), r * Math.sin(rad(deg)), z];

// a solid from its outline at the bottom and its height
async function solid(name, outline, height, material) {
  const top = outline.map(([x, y, z]) => [x, y, z + height]);
  const sides = outline.map((p, i) => {
    const j = (i + 1) % outline.length;
    return [p, outline[j], top[j], top[i]];
  });
  const { group } = await run({ cmd: "begin_group", name });
  await run({ cmd: "polygons", items: [[...outline].reverse(), top, ...sides] });
  await run({ cmd: "end_group" });
  await run({ cmd: "paint", ids: [group], material });
}
const ring = (r, x, y, z, n) => Array.from({ length: n }, (_, i) => {
  const [a, b] = at(r, (i * 360) / n, 0);
  return [x + a, y + b, z];
});

await run({ cmd: "material", name: "Oak", color: [0.79, 0.6, 0.39] });
await run({ cmd: "material", name: "Steel", color: [0.29, 0.31, 0.34] });

await solid("Post", ring(0.06, 0, 0, 0, 16), steps * rise + (rail ? 0.9 : 0), "Steel");
for (let i = 0; i < steps; i++) {
  const z = (i + 1) * rise - 0.04, a = i * turn;
  await solid("Tread " + (i + 1), [at(0.07, a, z), at(width, a, z), at(width, a + turn / 2, z), at(width, a + turn, z), at(0.07, a + turn, z)], 0.04, "Oak");
  if (!rail) continue;
  const [x, y] = at(width - 0.05, a + turn / 2, 0);
  await solid("Baluster " + (i + 1), ring(0.012, x, y, z + 0.04, 8), 0.9, "Steel");
}
print(steps + " steps, " + (steps * rise).toFixed(2) + " m up");
`;

const LOUVRE = `# Louvre panel, written for SketchUp's Ruby API
slats = 9      # [3:20]
width = 900    # [300:50:2000]
gap = 90       # [40:5:200]

group = Sketchup.active_model.active_entities.add_group
group.name = "Slats"
slats.times do |i|
  z = (i * gap).mm
  face = group.entities.add_face([0, 0, z], [width.mm, 0, z], [width.mm, 60.mm, z + 40.mm], [0, 60.mm, z + 40.mm])
  face.pushpull(15.mm)
end
`;

const COUNT = `// Counts what is in the model, by name. It changes nothing.
const { groups, instances } = await run({ cmd: "info" });
const count = {};
for (const thing of [...groups, ...instances]) {
  const name = thing.name.replace(/\\s*\\d+$/, "") || "(no name)";
  count[name] = (count[name] || 0) + 1;
}
const names = Object.keys(count).sort((a, b) => count[b] - count[a]);
if (!names.length) print("Nothing here yet: no groups or components.");
for (const name of names) print(count[name] + " × " + name);
`;

const SCAD = `// A bolted plate in OpenSCAD. Move the sliders to resize it.
width = 60;      // [20:120]
depth = 40;      // [20:120]
thick = 6;       // [2:20]
hole = 3;        // [2:8]
$fn = 48;

module bolt_holes(t) {
  for (x = [8, width - 8], y = [8, depth - 8])
    translate([x, y, -1]) cylinder(h = t + 2, r = hole);
}

difference() {
  cube([width, depth, thick]);
  bolt_holes(thick);
  // a shallow pocket in the middle
  translate([width / 4, depth / 4, thick - 2])
    cube([width / 2, depth / 2, 3]);
}
`;

export const samples = (): Script[] => [
  { id: "sample-stair", name: "Spiral stair", lang: "javascript", code: STAIR, object: true },
  { id: "sample-louvre", name: "Louvre panel", lang: "ruby", code: LOUVRE, object: true },
  { id: "sample-plate", name: "Bolted plate", lang: "openscad", code: SCAD, object: true },
  { id: "sample-count", name: "Count parts", lang: "javascript", code: COUNT, object: false },
];
/** What a new script starts as. */
export const BLANK = `const size = 1;   // [0.1:0.1:5]

const { face } = await run({ cmd: "rect", from: [0, 0, 0], to: [size, size, 0] });
await run({ cmd: "pushpull", face, distance: size });
`;
