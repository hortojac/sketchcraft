import { fileName } from "./filestamp";
import type { MenuAction } from "./menuactions";
import type { Menu, MenuItem } from "./menumodel";
import { cleanText } from "./pluginclean";
import type { RecentFile } from "./recent";

/** Both the native and the drawn menu use the same actions. Never embed a path in an action id. */
export function withRecent(menus: Menu[], actions: Record<string, MenuAction>, files: RecentFile[], open: (path: string) => void, clear: () => void): Menu[] {
  const names = files.map((f) => fileName(f.path));
  const items: MenuItem[] = files.map(({ path, at }, i) => {
    const id = `file.recent.${at}.${i}`;
    actions[id] = { enabled: true, run: () => open(path) };
    const name = names[i];
    const duplicate = names.indexOf(name) !== names.lastIndexOf(name);
    const text = duplicate ? name + " — " + path.slice(0, -name.length) : name;
    return { id, text: cleanText(text, 4096), title: cleanText(path, 4096) };
  });
  if (items.length) {
    actions["file.clearRecent"] = { enabled: true, run: clear };
    items.push({ sep: true }, { id: "file.clearRecent", label: "menu.clearRecent" });
  } else {
    actions["file.noRecent"] = { enabled: false, run: () => {} };
    items.push({ id: "file.noRecent", label: "menu.noRecent" });
  }
  return menus.map((menu) => {
    if (menu.id !== "file") return menu;
    const entries = [...menu.items];
    const index = entries.findIndex((it) => "id" in it && it.id === "file.open");
    entries.splice(index + 1, 0, { label: "menu.openRecent", items });
    return { ...menu, items: entries };
  });
}
