// Which guide line is picked (#732): Select picks one (a click on it), Delete removes just that one. Like a dimension
// it is a note, not geometry, so it is not in the selection (`Sel`); picking geometry lets go of it.
import { pickDimension, pickedDimensions, subscribeDimension } from "./dimsel";
import { createPickStore } from "./pickstore";

const store = createPickStore();

export const pickedGuide = store.get;
export function pickGuide(id: number | null) {
  if (id != null) pickDimension(null);
  store.pick(id);
}
// a guide and dimensions are never picked at once, so Delete never takes the one that isn't meant
subscribeDimension(() => pickedDimensions().length > 0 && store.pick(null));
export const subscribeGuide = store.subscribe;

/** The picked guide's id, kept up to date. */
export const usePickedGuide = store.use;
