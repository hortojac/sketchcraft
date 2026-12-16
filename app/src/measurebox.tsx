// The Value box's reading: what the tool in hand measures right now ("Distance", "1.25 m"). It changes at every pointer
// move of a drag, so it is kept outside the app's own state, and only the box is drawn again. Held in the app, each move
// drew the whole window again (the Outliner's rows too), and a drag in a model with many groups trailed behind the pointer.
import { useSyncExternalStore, type ChangeEvent, type KeyboardEvent, type Ref } from "react";
import { useLocale } from "./locale";

export interface Reading {
  label: string;
  value: string;
}

let now: Reading = { label: "", value: "" };
const listeners = new Set<() => void>();

export const reading = () => now;

export function setReading(label: string, value: string) {
  if (now.label === label && now.value === value) return;
  now = { label, value };
  listeners.forEach((f) => f());
}

export function subscribeReading(f: () => void) {
  listeners.add(f);
  return () => void listeners.delete(f);
}

/** The box's label and field: what is typed, over what is measured. */
export function MeasureFields({ ref, typed, onChange, onKeyDown }: { ref: Ref<HTMLInputElement>; typed: string; onChange: (e: ChangeEvent<HTMLInputElement>) => void; onKeyDown: (e: KeyboardEvent<HTMLInputElement>) => void }) {
  const { t } = useLocale();
  const { label, value } = useSyncExternalStore(subscribeReading, reading);
  return (
    <>
      <label className={label ? "" : "idle"}>{label || t("app.value")}</label>
      <input ref={ref} value={typed} placeholder={value || t("app.typeEnter")} onChange={onChange} onKeyDown={onKeyDown} />
    </>
  );
}
