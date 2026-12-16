import * as THREE from "three";
import { HDRLoader } from "three/examples/jsm/loaders/HDRLoader.js";

// The model's HDRI (#44) in the 3D view: a Radiance .hdr picture that lights the Live render (reflections and ambient light
// from a reflection map) and shows behind the model, laid the way the engine's renders lay it.

/** The picture as the view uses it: `sky` is drawn behind the model, `light` is what lights and reflects in it. */
export interface HdriLight {
  sky: THREE.Texture;
  light: THREE.Texture;
  dispose(): void;
}

/** The engine's limits (core/src/hdri.rs). */
const MAX_WIDTH = 4096;
const MAX_HEIGHT = 2048;

/** Throws unless an .hdr's header says a size the engine takes. The loader makes room for whatever size the header names, so
 *  this is asked first. The loader takes the first size line once it knows the format, wherever they stand: every one there is has to be fine. */
export function checkHdrSize(bytes: Uint8Array): void {
  const head = new TextDecoder("latin1").decode(bytes.subarray(0, 65536)).split("\n");
  const format = head.findIndex((l) => /^\s*FORMAT=/.test(l));
  const sizes = head.map((l) => /^\s*-Y\s+(\d+)\s+\+X\s+(\d+)\s*$/.exec(l)).filter((m) => m !== null);
  if (format < 0 || !sizes.length || sizes.some(([, h, w]) => !(+w > 0 && +w <= MAX_WIDTH && +h > 0 && +h <= MAX_HEIGHT))) throw new Error("that HDRI is over the size SketchCraft takes, or isn't one");
}

/** Read an .hdr (base64, as the engine keeps it) and make it a reflection map. The bytes are parsed here: the page may not fetch a data: URL. */
export function loadHdriLight(renderer: THREE.WebGLRenderer, base64: string): HdriLight {
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  checkHdrSize(bytes);
  const sky = new HDRLoader().createDataTexture(bytes.buffer);
  sky.mapping = THREE.EquirectangularReflectionMapping;
  sky.colorSpace = THREE.LinearSRGBColorSpace;
  const pmrem = new THREE.PMREMGenerator(renderer);
  const target = pmrem.fromEquirectangular(sky);
  pmrem.dispose();
  return { sky, light: target.texture, dispose: () => (sky.dispose(), target.dispose()) };
}

/** The turn the view's environment takes for an HDRI turned `degrees` counter-clockwise (seen from above). three turns the picture
 *  as an object: first from its own world (Y up) to the model's (Z up), then round Z. The middle of the picture looks along +X. */
export function hdriRotation(degrees: number): THREE.Euler {
  const upright = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), Math.PI / 2);
  const turn = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 0, 1), THREE.MathUtils.degToRad(degrees));
  return new THREE.Euler().setFromQuaternion(turn.multiply(upright));
}
