// Display units. The engine always works in meters; how a length is worded and what a typed one means is Rust
// (viewmath/src/units.rs, #729), so a label on the screen, a drawing sheet and an export all read the same.
import { lengthLabel, typedLength, typedLengths } from "./viewmath";

export type Units = "m" | "cm" | "mm" | "ft" | "in";

export const UNIT_OPTIONS: { id: Units; label: string }[] = [
  { id: "m", label: "Meters" },
  { id: "cm", label: "Centimeters" },
  { id: "mm", label: "Millimeters" },
  { id: "ft", label: "Feet & inches" },
  { id: "in", label: "Inches" },
];

export function formatLength(m: number, units: Units | string): string {
  return lengthLabel(m, units);
}

/** One typed length (2.5, 250cm, 10' 6 1/2"; no commas) to meters, or NaN. A bare number is in the current unit. */
export function parseLength(raw: string, units: Units | string): number {
  return typedLength(raw, units);
}

/** Split typed text into lengths: "8,12", "8' 12'", "10'6\" 12'". */
export function parseLengths(text: string, units: Units | string): number[] {
  return typedLengths(text, units);
}
