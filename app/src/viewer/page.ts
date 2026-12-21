// What the page File > Export > Web page writes carries (core/src/webexport.rs): read here, checked as the untrusted input
// it is (the folder may have been edited or served from anywhere), with no DOM, so tests can use it.
import { cleanLabel } from "../pluginclean";
import { BACKGROUNDS, FACES } from "../styledefaults";
import type { Backdrop, FaceStyle, Styles } from "../viewport/types";
import type { Vec3 } from "../engine";
import type { CapHatch, Family } from "../viewport/hatchshader";
import type { CutAnswer } from "../viewport/sectioncap";

export const PAGE_FORMAT = 2;
/** the name `model.js` puts the page's data under (webexport.rs `GLOBAL`) */
export const PAGE_GLOBAL = "SKETCHCRAFT_PAGE";

export interface PageCamera {
  eye: Vec3;
  target: Vec3;
  fov: number;
}
export type PageStyle = Partial<Pick<Styles, "face" | "background" | "profiles" | "sketchy" | "extensions" | "edges" | "shadows" | "xray" | "vertexColors" | "ao" | "backEdges" | "parallel">>;

/** The controls a page can show, in the order it shows them (core/src/webexport.rs `CONTROLS`). */
export const PAGE_CONTROLS = ["iso", "top", "front", "right", "plan", "xray", "parallel", "shadows", "edges", "backEdges", "sections"] as const;
export type PageControl = (typeof PAGE_CONTROLS)[number];
/** What a page shows when the author chose nothing (webexport.rs `DEFAULT_CONTROLS`): back edges are for line work. */
export const DEFAULT_PAGE_CONTROLS: readonly PageControl[] = PAGE_CONTROLS.filter((c) => c !== "backEdges");
/** The standard views among them, and the switches (each is a style flag of the same name) */
export const VIEW_CONTROLS = ["iso", "top", "front", "right"] as const;
export const SWITCH_CONTROLS = ["xray", "parallel", "shadows", "edges", "backEdges"] as const;

/** A section plane the model saved, and the cut the app draws on it (null: too big to carry, or nothing there) */
export interface PageSection {
  name: string;
  origin: Vec3;
  normal: Vec3;
  cut: CutAnswer | null;
  /** cutting when the model was saved (several can cut at once) */
  active: boolean;
}
/** A floor's plan: the level plane a little above it (keeping what is below) and its cut, as the Floors panel draws it */
export interface PagePlan {
  /** the height of the floor */
  level: number;
  origin: Vec3;
  normal: Vec3;
  cut: CutAnswer | null;
}
export interface PageScene {
  name: string;
  camera: PageCamera;
  /** which of the pictures of the model this scene shows */
  picture: number;
  style?: PageStyle;
  section?: { origin: Vec3; normal: Vec3 };
}
export interface PageData {
  title: string;
  background: Backdrop | null;
  autoRotate: boolean;
  style: PageStyle;
  camera: PageCamera | null;
  /** the scene the page opens on, or null: the view the window had */
  start: number | null;
  scenes: PageScene[];
  /** the scene of each picture, as base64 text */
  pictures: string[];
  controls: PageControl[];
  /** the model's section planes, the one cutting when it was saved first */
  sections: PageSection[];
  /** the model was saved with a section cutting: the page opens cut */
  sectionsOn: boolean;
  /** each floor's plan, lowest first */
  plans: PagePlan[];
}

const FLAGS = ["profiles", "sketchy", "extensions", "edges", "shadows", "xray", "vertexColors", "ao", "backEdges", "parallel"] as const;
const MIN_FOV = 5;
const MAX_FOV = 120;
const DEFAULT_FOV = 40;
/** the most scenes and pictures a page lists: far more than a model has */
const MAX_SCENES = 500;
const MAX_PICTURES = 64;
const MAX_SECTIONS = 12;
/** the most floors a page carries a plan of (webexport.rs `MAX_PLANS`) */
const MAX_PLANS = 12;
/** the most hatch families and dashes, as the shader takes them (viewport/hatchshader.ts) */
const MAX_FAMILIES = 16;
const MAX_DASHES = 16;
const HEX_COLOR = /^#[0-9a-f]{3,8}$/i;

const isObject = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);
const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const vec3 = (v: unknown): Vec3 | null => (Array.isArray(v) && v.length === 3 && v.every(finite) ? [v[0], v[1], v[2]] : null);

/** A list of numbers, three to a point (a list of triangles or segments), or nothing. */
const points = (v: unknown): number[] => (Array.isArray(v) && v.length % 3 === 0 && v.every(finite) ? (v as number[]) : []);
const color = (v: unknown, fallback: string) => (typeof v === "string" && HEX_COLOR.test(v) ? v : fallback);
const pair = (v: unknown): [number, number] | null => (Array.isArray(v) && v.length === 2 && v.every(finite) ? [v[0], v[1]] : null);

function readFamily(v: unknown): Family | null {
  if (!isObject(v) || !finite(v.angle) || !Array.isArray(v.dash) || v.dash.length > MAX_DASHES || !v.dash.every(finite)) return null;
  const base = pair(v.base);
  const offset = pair(v.offset);
  return base && offset ? { angle: v.angle, base, offset, dash: v.dash as number[] } : null;
}

function readHatch(v: unknown): CapHatch | null {
  if (!isObject(v) || !Array.isArray(v.families) || v.families.length > MAX_FAMILIES) return null;
  const families = v.families.map(readFamily);
  const [origin, u, w] = [vec3(v.origin), vec3(v.u), vec3(v.v)];
  if (!families.every((f): f is Family => !!f) || !origin || !u || !w || !finite(v.weight_mm)) return null;
  return { tag: String(v.tag), color: color(v.color, ""), weight_mm: v.weight_mm, fill: points(v.fill), families, origin, u, v: w };
}

const listOf = <T>(v: unknown, read: (x: unknown) => T | null): T[] => (Array.isArray(v) ? v.slice(0, MAX_SCENES).map(read).filter((x): x is T => x != null) : []);

/** A cut as the engine worked it out: only what is drawn, with every number checked. */
export function readCut(v: unknown): CutAnswer | null {
  if (!isObject(v)) return null;
  return {
    fill: points(v.fill),
    lines: points(v.lines),
    hatchFill: points(v.hatchFill),
    hatches: listOf(v.hatches, readHatch),
    hatch: listOf(v.hatch, (h) => (isObject(h) ? { tag: String(h.tag), color: color(h.color, ""), lines: points(h.lines) } : null)),
    solid: listOf(v.solid, (h) => (isObject(h) ? { tag: String(h.tag), color: color(h.color, "#000000"), fill: points(h.fill) } : null)),
    outlines: listOf(v.outlines, (h) => (isObject(h) && finite(h.weight_mm) ? { tag: String(h.tag), weight_mm: h.weight_mm, color: color(h.color, "#000000"), lines: points(h.lines) } : null)),
  };
}

function readSection(v: unknown): PageSection | null {
  if (!isObject(v) || typeof v.name !== "string") return null;
  const origin = vec3(v.origin);
  const normal = vec3(v.normal);
  return origin && normal && (normal[0] || normal[1] || normal[2]) ? { name: cleanLabel(v.name), origin, normal, cut: readCut(v.cut), active: v.active === true } : null;
}

function readPlan(v: unknown): PagePlan | null {
  if (!isObject(v) || !finite(v.level)) return null;
  const origin = vec3(v.origin);
  const normal = vec3(v.normal);
  return origin && normal && (normal[0] || normal[1] || normal[2]) ? { level: v.level, origin, normal, cut: readCut(v.cut) } : null;
}

export function readCamera(v: unknown): PageCamera | null {
  if (!isObject(v)) return null;
  const eye = vec3(v.eye);
  const target = vec3(v.target);
  if (!eye || !target) return null;
  const fov = finite(v.fov) && v.fov >= MIN_FOV && v.fov <= MAX_FOV ? v.fov : DEFAULT_FOV;
  return { eye, target, fov };
}

export function readStyle(v: unknown): PageStyle {
  const out: PageStyle = {};
  if (!isObject(v)) return out;
  if (typeof v.face === "string" && FACES.includes(v.face)) out.face = v.face as FaceStyle;
  if (typeof v.background === "string" && BACKGROUNDS.includes(v.background)) out.background = v.background as Backdrop;
  for (const k of FLAGS) if (typeof v[k] === "boolean") out[k] = v[k] as boolean;
  return out;
}

/** The data is not in a version of the format this viewer knows (a newer export, or not a model at all). */
export class PageFormatError extends Error {}

/** The page's data, or an error saying what is wrong with it. `model.js` carries this as a script, the online viewer's model file as JSON: the same data. */
export function readPage(raw: unknown): PageData {
  if (!isObject(raw) || raw.format !== PAGE_FORMAT) throw new PageFormatError("this page's data is not in a form the viewer knows");
  const pictures = Array.isArray(raw.pictures) ? raw.pictures.filter((p): p is string => typeof p === "string") : [];
  if (!pictures.length || pictures.length > MAX_PICTURES) throw new Error("this page holds no model");
  const scenes: PageScene[] = [];
  for (const s of (Array.isArray(raw.scenes) ? raw.scenes : []).slice(0, MAX_SCENES)) {
    if (!isObject(s) || typeof s.name !== "string") continue;
    const camera = readCamera(s.camera);
    if (!camera) continue;
    const picture = Number.isInteger(s.picture) && (s.picture as number) >= 0 && (s.picture as number) < pictures.length ? (s.picture as number) : 0;
    const out: PageScene = { name: cleanLabel(s.name), camera, picture };
    if (isObject(s.style)) out.style = readStyle(s.style);
    if (isObject(s.section)) {
      const origin = vec3(s.section.origin);
      const normal = vec3(s.section.normal);
      if (origin && normal && (normal[0] || normal[1] || normal[2])) out.section = { origin, normal };
    }
    scenes.push(out);
  }
  const background = typeof raw.background === "string" && BACKGROUNDS.includes(raw.background) ? (raw.background as Backdrop) : null;
  const start = Number.isInteger(raw.start) && (raw.start as number) >= 0 && (raw.start as number) < scenes.length ? (raw.start as number) : null;
  const controls = PAGE_CONTROLS.filter((c) => Array.isArray(raw.controls) && raw.controls.includes(c));
  const sections = listOf(raw.sections, readSection).slice(0, MAX_SECTIONS);
  const plans = listOf(raw.plans, readPlan).slice(0, MAX_PLANS);
  return { title: typeof raw.title === "string" ? raw.title : "", background, autoRotate: raw.autoRotate === true, style: readStyle(raw.style), camera: readCamera(raw.camera), start, scenes, pictures, controls, sections, sectionsOn: raw.sectionsOn === true && sections.length > 0, plans };
}

/** Base64 text as the bytes it stands for. */
export function bytesOf(b64: string): ArrayBuffer {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out.buffer;
}

/** The look a scene gives the page: the page's own style, then the scene's, then the background the person chose. */
export function styleOf(page: PageData, scene: PageScene | null): PageStyle {
  const style = { ...page.style, ...(scene?.style ?? {}) };
  if (page.background) style.background = page.background;
  return style;
}
