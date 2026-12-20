// The engine reports only counts. Keep the translation and layout here.
type Translate = (key: string) => string;
const labels: Record<string, string> = {
  stairs: "build.stairs", wall: "build.wall", roof: "build.roof", column: "tool.column",
  sweep: "asm.sweep", railing: "asm.railing", loft: "loft.name", curves: "anim.key.interp",
  subdivision: "skp.subdivision", axes: "skp.axes", cut: "cut.title", styles: "classictray.styles",
  edgeStyles: "outliner.tagStyle", options: "entity.options", attributes: "entity.attributes",
  vertexColors: "menu.vertexColors", lightmap: "uv.lightmap", finish: "skp.finish", uv: "skp.uv",
  dimensions: "vp.m.dimensions", text: "arch.textTool", swings: "skp.swings", scenes: "wsstrip.scenes",
  sceneStyles: "classictray.styles", sceneCuts: "views.sections", scenePhotos: "matchphoto.title",
  guides: "skp.guides", sections: "views.sections", animation: "anim.title", clips: "wsstrip.timeline",
  clouds: "outliner.clouds", sheets: "dialog.sheetsTitle", plugins: "menu.plugins",
  environment: "classictray.environments", location: "app.location", ifc: "entity.ifcType",
  seams: "uv.seams.marked", unused: "skp.unused", units: "app.units",
  lockedTags: "skp.lockedTags", photo: "matchphoto.title",
};

/** Empty means the copy can go straight to the picker. */
export function skpWarning(report: unknown, tr: Translate): string {
  const sections: string[] = [];
  for (const kind of ["geometry", "changed", "omitted"] as const) {
    const counts = (report as Record<string, unknown> | null)?.[kind];
    if (!counts || typeof counts !== "object" || Array.isArray(counts)) return tr("skp.limits");
    const lines = Object.entries(counts).flatMap(([key, n]) => {
      if (typeof n !== "number" || n <= 0) return [];
      const label = key === "hdri" ? "HDRI" : labels[key] ? tr(labels[key]) : key;
      const prefix = ["sceneStyles", "sceneCuts", "scenePhotos"].includes(key) ? tr("wsstrip.scenes") + " · " : "";
      return [`• ${prefix}${label} × ${n}`];
    });
    if (lines.length) sections.push([tr(`skp.${kind}`), ...lines].join("\n"));
  }
  return sections.length ? [...sections, tr("skp.limits")].join("\n\n") : "";
}
