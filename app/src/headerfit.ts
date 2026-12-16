// The workspace tabs give way when the menus need their room. How wide the menus are depends on the language and the
// system's font, so it is measured: a width that suits English put the last Spanish menu under the first tab.
import { useLayoutEffect, type RefObject } from "react";

/** Marks the top bar `data-crowded` while its menus reach the workspace tabs (which are also in View > Workspaces). */
export function useHeaderFit(header: RefObject<HTMLElement | null>, key: unknown) {
  useLayoutEffect(() => {
    const el = header.current;
    const menus = el?.querySelector(".menubar");
    const tabs = el?.querySelector(".ws-switch");
    if (!el || !menus || !tabs) return;
    // (hidden tabs keep their place, so this doesn't flip back and forth)
    const look = () => {
      const [m, t] = [menus.getBoundingClientRect(), tabs.getBoundingClientRect()];
      // on an upright phone the tabs have a row of their own, which the menus can't reach
      el.toggleAttribute("data-crowded", m.right > t.left && m.bottom > t.top && t.bottom > m.top);
    };
    const watch = new ResizeObserver(look);
    for (const x of [el, menus, tabs]) watch.observe(x);
    look();
    return () => watch.disconnect();
  }, [header, key]);
}
