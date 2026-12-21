// The menu bar as data: which menus there are, what is in them, and the id of the action each item runs.
// The actions themselves are in menuactions.ts; the menus are drawn by menubar.tsx. This file is pure (no React),
// so the Vitest suite checks that every item has an action and that its shortcut comes from the shortcuts list.
//
// An item's `id` is the id of its action. Where a shortcut exists it is the same id the shortcuts list uses
// ("file.save", "tool:line", "view.xray"), so the key shown beside the item is whatever the person has set.

import { WORKSPACES } from "./workspace";
import { WHEEL_MODES } from "./viewport/wheel";
import { LANGUAGE_IDS } from "./languages";
import { PLUGINS_UI } from "./pluginsui";

/** one item of a menu */
export type MenuItem =
  | { sep: true }
  /** runs an action. `label` is a message id (locale-en.ts), `text` a name that is the same in every language. */
  | { id: string; label?: string; text?: string; title?: string; kind?: "check" | "radio"; tool?: boolean; /** a key shown beside it when the shortcuts list has none (the Key menu's, which the animation handles itself) */ hint?: string }
  | { label: string; items: MenuItem[] }
  /** items that come and go: the commands of the plugins that are on */
  | { slot: "plugins" };

export interface Menu {
  id: string;
  /** message id of its name */
  label: string;
  items: MenuItem[];
}

const SEP: MenuItem = { sep: true };
const act = (id: string, label: string, kind?: "check" | "radio"): MenuItem => ({ id, label, ...(kind ? { kind } : {}) });
/** a tool; `label` where its short name would read the same as another's (two kinds of "Arc") */
const tool = (name: string, label = `tool.${name}`): MenuItem => ({ id: `tool:${name}`, label, tool: label.startsWith("tool.") });

/** the formats of File > Export: [engine format, name]; the same name in every language */
export const EXPORT_FORMATS: [string, string][] = [
  ["glb", "glTF (.glb)…"],
  ["gltf", "glTF (.gltf)…"],
  ["fbx", "FBX (.fbx)…"],
  ["obj", "OBJ…"],
  ["stl", "STL (mm)…"],
  ["3mf", "3MF (mm)…"],
  ["skp", "SketchUp (.skp)…"],
  ["dae", "Collada (.dae)…"],
  ["kmz", "Google Earth (.kmz)…"],
  ["3ds", "3D Studio (.3ds)…"],
  ["usdz", "USDZ (.usdz)…"],
  ["dxf", "3D DXF (mm)…"],
  ["dwg", "DWG (AutoCAD)…"],
  ["ifc", "IFC (BIM)…"],
];

export const FACE_STYLES = ["textured", "physical", "shaded", "monochrome", "hiddenline", "wireframe"] as const;
export const BACKGROUNDS = ["sky", "daylight", "default", "grey", "paper", "blueprint", "night"] as const;
/** a background's name, as the Styles panel says it ("default" is the plain one with a grid; "sky" is sky and ground) */
export const bgLabel = (b: string) => (b === "sky" ? "menu.bg.default" : b === "daylight" ? "app.bg.daylight" : b === "default" ? "app.bg.default" : `menu.bg.${b}`);
export const LAYOUTS = ["floating", "classic", "side", "web", "desktop"] as const;
export const LANGUAGES = ["system", ...LANGUAGE_IDS] as const;

export const MENUS: Menu[] = [
  {
    id: "file",
    label: "menu.file",
    items: [
      act("file.new", "menu.new"),
      act("file.open", "menu.open"),
      SEP,
      act("file.save", "menu.save"),
      act("file.saveas", "menu.saveAs"),
      act("file.restore", "menu.restore"),
      SEP,
      act("file.import", "menu.import"),
      act("file.upload", "menu.upload"),
      {
        label: "menu.export",
        items: [
          ...EXPORT_FORMATS.map(([k, text]): MenuItem => ({ id: `file.export.${k}`, text })),
          act("file.export.pdf", "menu.pdf"),
          act("file.export.png", "menu.png"),
          act("file.exporttexture", "menu.exportTexture"),
          act("file.export.tour", "menu.tour"),
          act("file.export.flipbook", "menu.flipbook"),
          act("file.export.web", "menu.webPage"),
          act("file.export.section.svg", "menu.svgSection"),
          act("file.export.section.dxf", "menu.dxfSection"),
          act("file.export.view.dxf", "menu.dxfView"),
        ],
      },
      act("file.render", "menu.render"),
      act("file.rendercraft", "menu.renderCraft"),
      act("file.renderblender", "menu.renderBlender"),
      SEP,
      act("file.blueprint", "menu.blueprint"),
      act("file.layout", "menu.layout"),
      act("file.sheets", "menu.sheets"),
      act("file.timeline", "menu.timeline"),
      SEP,
      act("file.location", "menu.location"),
      act("file.text3d", "menu.text3d"),
      act("file.livelink", "menu.liveLink"),
      act("file.groupbuild", "menu.groupBuild"),
      act("file.warehouse", "menu.warehouse"),
      act("file.sharemodel", "menu.shareModel"),
      act("file.report", "menu.report"),
      SEP,
      { label: "menu.plugins", items: [{ slot: "plugins" }, act("win.plugins", "menu.manage"), act("file.getplugins", "menu.getPlugins")] },
    ],
  },
  {
    id: "edit",
    label: "menu.edit",
    items: [
      act("edit.undo", "menu.undo"),
      act("edit.redo", "menu.redo"),
      SEP,
      act("edit.cut", "menu.cut"),
      act("edit.copy", "menu.copy"),
      act("edit.paste", "menu.paste"),
      act("edit.pasteinplace", "menu.pasteInPlace"),
      act("edit.delete", "menu.delete"),
      SEP,
      act("edit.selectall", "menu.selectAll"),
      act("edit.selectnone", "menu.selectNone"),
      act("edit.growsel", "menu.growSel"),
      act("edit.shrinksel", "menu.shrinkSel"),
      SEP,
      act("edit.group", "menu.group"),
      act("edit.makecomponent", "menu.component"),
      act("edit.explode", "menu.explode"),
      SEP,
      act("edit.hide", "menu.hide"),
      act("edit.unhide", "menu.unhide"),
      SEP,
      act("edit.clearguides", "menu.clearGuides"),
      act("edit.resetaxes", "menu.resetAxes"),
    ],
  },
  {
    id: "view",
    label: "menu.view",
    items: [
      { label: "menu.workspaces", items: [...WORKSPACES.map((w): MenuItem => ({ id: `ws.${w.id}`, label: `app.ws.${w.id}.name`, kind: "radio" }))] },
      { label: "menu.faceStyle", items: FACE_STYLES.map((f) => act(`view.face.${f}`, `menu.face.${f}`, "radio")) },
      { label: "menu.background", items: BACKGROUNDS.map((b) => act(`view.bg.${b}`, bgLabel(b), "radio")) },
      SEP,
      act("view.shadows", "menu.shadows", "check"),
      act("view.hidden", "menu.hiddenGeometry", "check"),
      act("view.xray", "menu.xray", "check"),
      act("view.backedges", "menu.backEdges", "check"),
      act("view.edges", "menu.edges", "check"),
      act("view.profiles", "menu.profiles", "check"),
      act("view.vertexcolors", "menu.vertexColors", "check"),
      act("view.sketchy", "menu.sketchy", "check"),
      act("view.ao", "menu.ao", "check"),
      act("view.live", "menu.live", "check"),
      SEP,
      act("view.notes", "menu.notes", "check"),
      act("view.coach", "menu.coach", "check"),
      act("view.hiderest", "menu.hideRest", "check"),
      act("view.laidout", "menu.layOutParts", "check"),
      SEP,
      act("view.plan", "menu.plan"),
      act("view.section.clear", "menu.clearSection"),
      SEP,
      act("view.panel.left", "menu.leftPanel", "check"),
      act("view.panel.right", "menu.rightPanel", "check"),
      { label: "menu.toolbarLayout", items: LAYOUTS.map((l) => act(`view.layout.${l}`, `menu.layout.${l}`, "radio")) },
      { label: "menu.scrollWheel", items: [...WHEEL_MODES.map((m) => act(`view.wheel.${m}`, `menu.wheel.${m}`, "radio")), SEP, act("view.mouse", "menu.mouseCustomize")] },
      act("view.customize", "menu.customizeWs"),
      // Settings, Themes and the language are in Window › Settings, their one home (#599)
    ],
  },
  {
    id: "camera",
    label: "menu.camera",
    items: [
      { label: "menu.standardViews", items: ["iso", "top", "front", "right", "back", "left"].map((v) => act(`view.${v}`, `menu.view.${v}`)) },
      act("view.fit", "menu.fit"),
      act("view.prev", "menu.prevView"),
      act("view.next", "menu.nextView"),
      SEP,
      act("view.perspective", "menu.perspective", "radio"),
      act("view.parallel", "menu.parallel", "radio"),
      act("view.glide", "menu.glide", "check"),
      act("view.quad", "menu.fourViews", "check"),
      SEP,
      tool("orbit"),
      tool("pan"),
      tool("zoom"),
      tool("zoomwindow"),
      SEP,
      tool("position"),
      tool("lookaround"),
      tool("walk"),
    ],
  },
  {
    id: "draw",
    label: "menu.draw",
    items: [
      tool("line"),
      tool("freehand"),
      tool("spline"),
      SEP,
      tool("arc", "menu.tool.arc"),
      tool("arccenter", "menu.tool.arccenter"),
      tool("arc3"),
      tool("pie"),
      SEP,
      tool("rect"),
      tool("rrect"),
      tool("circle"),
      tool("polygon"),
      tool("torus"),
      SEP,
      tool("wall"),
      tool("room"),
    ],
  },
  {
    id: "tools",
    label: "menu.tools",
    items: [
      tool("select"),
      SEP,
      tool("move"),
      tool("rotate"),
      tool("scale"),
      SEP,
      tool("push"),
      tool("wallpull"),
      tool("followme"),
      act("tools.loft", "menu.loft"),
      act("tools.profilesweep", "menu.profileSweep"),
      act("tools.railing", "menu.railing"),
      tool("offset"),
      tool("inset"),
      tool("insertloop"),
      tool("knife"),
      // Mesh clean-up on the picked edges, faces or points (#316)
      { label: "menu.mesh", items: [act("mesh.merge", "menu.mesh.merge"), act("mesh.mergeDistance", "menu.mesh.mergeDistance"), act("mesh.collapse", "menu.mesh.collapse"), act("mesh.dissolve", "menu.mesh.dissolve")] },
      SEP,
      tool("tape"),
      tool("dimension"),
      tool("text"),
      SEP,
      tool("paint"),
      tool("vpaint"),
      tool("tpaint"),
      act("tools.newpainttexture", "menu.newPaintTexture"),
      act("tools.projecttexture", "menu.projectTexture"),
      act("tools.positiontexture", "menu.positionTexture"),
      act("tools.uveditor", "menu.uvEditor"),
      act("tools.photocraft", "menu.photocraft"),
      act("tools.texturecraft", "menu.texturecraft"),
      tool("erase"),
      tool("section"),
      SEP,
      act("tools.fixmodel", "menu.fixModel"),
      act("tools.checkmodel", "menu.checkModel"),
      act("tools.printcheck", "menu.printCheck"),
      act("tools.deform", "menu.deform"),
      act("tools.cutplan", "menu.cutPlan"),
      act("tools.roundcorner", "menu.roundCorner"),
      act("tools.simplify", "menu.simplify"),
      { label: "menu.joinery", items: [act("tools.dado", "menu.dado"), act("tools.rabbet", "menu.rabbet"), act("tools.tenon", "menu.tenon")] },
      // Solid Tools (SketchUp's Tools menu): with two solids picked it runs on them; otherwise click one, then the other
      { label: "menu.solidTools", items: [act("tools.solid.outer_shell", "menu.solid.outerShell"), act("tools.solid.union", "menu.solid.union"), act("tools.solid.intersect", "menu.solid.intersect"), act("tools.solid.subtract", "menu.solid.subtract"), act("tools.solid.trim", "menu.solid.trim"), act("tools.solid.split", "menu.solid.split")] },
      SEP,
      act("tools.makefaces", "menu.makeFaces"),
      act("tools.flatten", "menu.flatten"),
      act("tools.thicken", "menu.thicken"),
    ],
  },
  {
    id: "window",
    label: "menu.window",
    items: [
      act("win.outliner", "menu.outliner"),
      act("win.library", "menu.library"),
      act("win.views", "menu.scenes"),
      act("win.info", "menu.entityInfo"),
      act("win.uveditor", "menu.uvEditor"),
      act("win.scratchpad", "pad.title", "check"),
      act("win.scripts", "scripts.title", "check"),
      SEP,
      act("win.graph", "win.graph"),
      act("win.dopesheet", "win.dopesheet"),
      act("win.display", "win.display"),
      SEP,
      act("win.lock", "arrange.lock", "check"),
      act("win.arrange", "arrange.reset"),
      SEP,
      act("win.settings", "menu.settings"),
      act("win.themes", "menu.themes"),
      act("win.keyeditor", "menu.customize"),
      act("win.spacemouse", "menu.spacemouse"),
      act("win.plugins", "menu.manage"),
    ],
  },
  {
    id: "help",
    label: "menu.help",
    items: [
      act("help.welcome", "menu.welcome"),
      act("help.learn", "menu.learn"),
      act("help.shortcuts", "menu.shortcuts"),
      act("help.search", "menu.commands"),
      SEP,
      act("help.updates", "menu.updates"),
      act("help.bug", "menu.bug"),
      SEP,
      act("help.about", "menu.about"),
    ],
  },
];

/** The Key menu: only in the Animate workspace (#412), between Tools and Window. */
export const KEY_MENU: Menu = {
  id: "key",
  label: "menu.key",
  items: [
    { id: "key.set", label: "key.set", hint: "S" },
    { id: "key.translate", label: "key.translate", hint: "⇧W" },
    { id: "key.rotate", label: "key.rotate", hint: "⇧E" },
    { id: "key.scale", label: "key.scale", hint: "⇧R" },
    act("key.camera", "key.camera"),
    SEP,
    { id: "key.auto", label: "key.auto", kind: "check" },
    act("key.delete", "key.delete"),
    act("key.copy", "key.copy"),
    act("key.paste", "key.paste"),
    SEP,
    {
      label: "key.tangents",
      items: [act("key.tan.auto", "anim.interp.auto"), act("key.tan.linear", "anim.interp.linear"), act("key.tan.stepped", "anim.interp.stepped"), act("key.tan.flat", "anim.interp.flat")],
    },
    act("key.bake", "key.bake"),
  ],
};

/** Where plugins are hidden (Android, see pluginsui.ts) there is no Plugins submenu and no Manage plugins: the built-ins' commands
 *  come last in Tools instead. */
export function withoutPluginScreens(menus: Menu[]): Menu[] {
  const gone = (it: MenuItem) => ("label" in it && it.label === "menu.plugins" && "items" in it) || ("id" in it && (it.id === "win.plugins" || it.id === "file.getplugins"));
  return menus.map((m) => {
    const items = m.items.filter((it) => !gone(it));
    // a separator left at the end of a menu goes too
    while (items.length && "sep" in items[items.length - 1]) items.pop();
    return m.id === "tools" ? { ...m, items: [...items, SEP, { slot: "plugins" }] } : { ...m, items };
  });
}

/** The menus to show in a workspace: the Key menu comes with Animate. `pluginScreens`: false on Android. */
export function menusFor(workspace: string, pluginScreens = PLUGINS_UI): Menu[] {
  const base = pluginScreens ? MENUS : withoutPluginScreens(MENUS);
  if (workspace !== "animate") return base;
  const at = base.findIndex((m) => m.id === "window");
  return [...base.slice(0, at), KEY_MENU, ...base.slice(at)];
}

/** every item that runs something, in menu order (submenus opened) */
export function leaves(items: MenuItem[] = MENUS.flatMap((m) => m.items)): Extract<MenuItem, { id: string }>[] {
  return items.flatMap((it) => ("sep" in it || "slot" in it ? [] : "items" in it ? leaves(it.items) : [it]));
}

/** "Move (Option/Ctrl to copy)" is "Move"; "Arc: ends, then bulge" is "Arc": the name a menu shows for a tool */
export const shortToolName = (name: string) => name.split(":")[0].split(" (")[0].trim();
