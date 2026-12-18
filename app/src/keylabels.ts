// What the shortcut lists call each command, in the person's language. keymap.ts keeps the English
// (and the ids); the words are looked up here when they're shown. Plugin commands keep their own labels.

import { toolLabel, type CommandDef } from "./keymap";

type T = (id: string) => string;

/** menu commands whose English is already in the catalogs; the rest are "keys.cmd.<id>" */
const EXISTING: Record<string, string> = {
  "file.new": "app.newModel", "file.open": "menu.open", "file.save": "menu.save", "file.saveas": "menu.saveAs", "file.import": "palette.import",
  "file.render": "menu.render", "file.renderblender": "menu.renderBlender", "file.rendercraft": "menu.renderCraft", "file.timeline": "menu.timeline", "edit.undo": "menu.undo", "edit.redo": "menu.redo", "edit.cut": "menu.cut",
  "edit.copy": "menu.copy", "edit.paste": "menu.paste", "edit.pasteinplace": "menu.pasteInPlace", "edit.selectall": "palette.selectAll",
  "edit.selectnone": "palette.selectNone", "edit.growsel": "menu.growSel", "edit.shrinksel": "menu.shrinkSel", "edit.delete": "menu.delete", "edit.makecomponent": "palette.makeComponent", "edit.unhide": "menu.unhide",
  "edit.clearguides": "menu.clearGuides", "view.iso": "dialog.view.iso", "view.top": "paper.insp.topView", "view.hidden": "palette.hidden",
  "view.xray": "menu.xray", "view.shadows": "menu.shadows", "view.edges": "menu.edges", "view.vertexcolors": "menu.vertexColors",
  "view.parallel": "menu.parallel", "view.quad": "menu.fourViews", "view.hiderest": "menu.hideRest", "view.laidout": "menu.layOutParts", "win.themes": "menu.themes",
  "win.plugins": "menu.manage", "help.shortcuts": "menu.shortcuts", "help.search": "palette.label",
};
/** tools whose list name differs from their short tool-bar name (see LABELS in keymap.ts) */
const TOOL_OWN = new Set(["arc", "arccenter", "text", "erase", "section"]);

/** a command's name in the language (English when no translation is found) */
export function commandLabel(d: CommandDef, t: T): string {
  const got = (id: string) => {
    const s = t(id);
    return s === id ? null : s;
  };
  if (d.id.startsWith("tool:")) {
    const id = d.id.slice(5);
    if (!TOOL_OWN.has(id)) {
      const s = got(`tool.${id}`);
      return s ? toolLabel(s.split(/[:：]/)[0].split(/\s*[(（]/)[0]) : d.label;
    }
    return got(`keys.cmd.tool.${id}`) ?? d.label;
  }
  if (d.id.startsWith("plugin:")) return d.label;
  if (/^ws\.(model|arch|design|previz)$/.test(d.id)) return t("keys.cmd.workspace").replace("{name}", () => String(t(`app.ws.${d.id.slice(3)}.name`)));
  return got(EXISTING[d.id] ?? `keys.cmd.${d.id}`) ?? d.label;
}

/** what reservedReason() says, by its English text */
const REASONS: Record<string, string> = {
  "Esc cancels what you're doing, so it can't be a shortcut.": "keys.why.esc",
  "Enter confirms a typed measurement (and leaves SubD mode), so it can't be a shortcut.": "keys.why.enter",
  "Tab shapes a SubD object, so it can't be a shortcut.": "keys.why.tab",
  "Backspace is a second Delete key, so it can't be a shortcut.": "keys.why.backspace",
  "The arrow keys lock the direction to an axis (and steer Walk), so they can't be shortcuts.": "keys.why.arrows",
  "Typing a number starts an exact measurement, so these keys can't be shortcuts.": "keys.why.digits",
  "Space is the Select tool (and held, orbits), so only Select can have it.": "keys.why.space",
  "Ctrl+Y is kept as a second Redo.": "keys.why.ctrlY",
  "These step through scenes, so they can't be shortcuts.": "keys.why.scenes",
  "Your computer uses this one (quit, close, hide, minimize, reload).": "keys.why.os",
  "Your computer uses this one (reload, full screen, developer tools).": "keys.why.osF",
};
export const reasonText = (why: string, t: T): string => (REASONS[why] ? t(REASONS[why]) : why);

/** an import's "left out" reason (made in sketchupkeys.ts / keymap.ts), in the language */
export function whyText(why: string, t: T, defs: CommandDef[] = []): string {
  const fill = (id: string, vars: Record<string, string>) => Object.entries(vars).reduce((s, [k, v]) => s.replaceAll(`{${k}}`, () => v), t(id));
  let m: RegExpExecArray | null;
  if ((m = /^“(.*)” isn't a key I know$/s.exec(why))) return fill("keys.why.notKeyIKnow", { v: m[1] });
  if ((m = /^“(.*)” isn't a key$/s.exec(why))) return fill("keys.why.notKey", { v: m[1] });
  if ((m = /^modifier flags (.*) aren't documented$/s.exec(why))) return fill("keys.why.flagsUndocumented", { v: m[1] });
  if ((m = /^modifier flags (.*) aren't ones I know$/s.exec(why))) return fill("keys.why.flagsUnknown", { v: m[1] });
  if ((m = /^(.*?) is already (.*)$/s.exec(why))) {
    const d = defs.find((x) => x.label === m![2]);
    return fill("keys.why.taken", { key: m[1], name: d ? commandLabel(d, t) : m[2] });
  }
  if ((m = /^([^:]*): (.*)$/s.exec(why)) && REASONS[m[2]]) return `${m[1]}: ${t(REASONS[m[2]])}`;
  return why;
}
