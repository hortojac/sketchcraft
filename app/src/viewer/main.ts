// The page File > Export > Web page writes (and the hosted shell, shell.ts, which loads a model from a link or a file): the model, drawn and moved around, and nothing that edits it. No React, no
// engine: `model.js` holds the scenes the engine already worked out (core/src/webexport.rs), read with the app's own decoder.
// Mouse: drag turns, right-drag or Shift-drag moves, wheel zooms. Touch: one finger turns, two fingers move and pinch.
// Controls the author chose: standard views, each floor's plan (cut a little above the floor, looked at from the top), X-ray /
// Parallel / Shadows / Edges / Back edges, and the model's saved section planes (on or off, which one). All of them only change how the model is looked at, never the model.
import "./viewer.scss";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import type { Scene, Vec3 } from "../engine";
import { decodeScene } from "../scenecodec";
import { BACKGROUNDS, hasSky, skyDome, tintSky } from "../viewport/colors";
import { FIT_RADIUS_FLOOR, fitDistance, fitRadius, MAX_PERSPECTIVE_NEAR, MIN_ZOOM_DISTANCE, perspectiveNear } from "../viewport/fit";
import { turnToCamera } from "../viewport/figures";
import { aimSun, groundGrid, HEMI_INTENSITY, makeLights, shadowCatcher, studioEnvironment } from "../viewport/lightrig";
import { sectionCap, type CutAnswer } from "../viewport/sectioncap";
import { isAxisView, VIEW_DIRECTIONS, type StandardView } from "../viewport/standardviews";
import { buildScene, type Built } from "./build";
import { bytesOf, styleOf, SWITCH_CONTROLS, VIEW_CONTROLS, type PageCamera, type PageControl, type PageData, type PageScene, type PageSection, type PageStyle } from "./page";
import { blendPose, easeInOut, VIEW_MOVE_MS, viewPose, type Pose } from "./views";

/** the view a model without a saved camera opens on (the app's isometric) */
const ISO_DIRECTION = new THREE.Vector3(...VIEW_DIRECTIONS.iso).normalize();
const FAR_PLANE = 20000;
/** the parallel camera's depth either side of its eye, as the 3D view has it */
const ORTHO_DEPTH = 10000;
/** two planes are the same one when this near: their directions, and how far apart along it (metres) */
const SAME_PLANE = 1e-6;
const DEFAULT_FOV = 40;
const MAX_PIXEL_RATIO = 2;
const AUTO_ROTATE_SPEED = 1.5;
const DAMPING = 0.14;
/** the floor sits a hair under the lowest point, so a face on it covers the grid */
const GROUND_GAP = 0.01;
/** a sky dome's size, as the 3D view keeps it */
const SKY_MAX = 5000;
/** how much of the sky's light a physically based face keeps */
const PHYSICAL_SKY_SHARE = 0.25;
/** how much more than the model's own radius the sun's shadow reaches */
const SUN_MARGIN = 5;

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

export function notice(kind: "broken" | "noGl") {
  const n = $("notice");
  n.textContent = n.dataset[kind] ?? "";
  n.hidden = false;
}

/** How a page is mounted. `setTitle`: the page's own title becomes the tab's (the exported folder, the author's own page; a model
 *  from someone else's link never renames the tab). */
export interface MountOptions {
  setTitle: boolean;
  /** what to do when the page cannot be drawn (default: the page's own notice). Nothing has been added to the page by then. */
  onFail?: (kind: "broken" | "noGl") => void;
}

/** Show `page`; false when this browser cannot draw it (the page says so). The data was read by `readPage` already. */
export function mount(page: PageData, { setTitle, onFail = notice }: MountOptions): boolean {
  const scenes = new Map<number, Scene>();
  const sceneOf = (picture: number) => {
    let s = scenes.get(picture);
    if (!s) scenes.set(picture, (s = decodeScene(bytesOf(page.pictures[picture]), undefined, { pickLists: false })));
    return s;
  };
  // the first scene is decoded before anything is added to the page: one that cannot be read leaves the page as it was
  try {
    sceneOf(page.start == null ? 0 : page.scenes[page.start].picture);
  } catch {
    onFail("broken");
    return false;
  }
  if (setTitle && page.title) document.title = page.title;
  const stage = $("stage");
  let renderer: THREE.WebGLRenderer;
  try {
    renderer = new THREE.WebGLRenderer({ antialias: true });
  } catch {
    onFail("noGl");
    return false;
  }
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, MAX_PIXEL_RATIO));
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  renderer.localClippingEnabled = true;
  stage.appendChild(renderer.domElement);

  const persp = new THREE.PerspectiveCamera(DEFAULT_FOV, 1, MAX_PERSPECTIVE_NEAR, FAR_PLANE);
  persp.up.set(0, 0, 1);
  const ortho = new THREE.OrthographicCamera(-1, 1, 1, -1, -ORTHO_DEPTH, ORTHO_DEPTH);
  ortho.up.set(0, 0, 1);
  /** the camera shown: the parallel one or the perspective one */
  let camera: THREE.PerspectiveCamera | THREE.OrthographicCamera = persp;
  const controls = new OrbitControls(persp as THREE.PerspectiveCamera | THREE.OrthographicCamera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = DAMPING;
  controls.screenSpacePanning = true;
  controls.zoomToCursor = true;
  controls.minDistance = MIN_ZOOM_DISTANCE;
  controls.autoRotateSpeed = AUTO_ROTATE_SPEED;

  const world = new THREE.Scene();
  const { hemi, sun } = makeLights();
  const grid = groundGrid();
  const catcher = shadowCatcher();
  const sky = skyDome();
  /** the section's cut faces, apart from the model so a section can come and go without building it again */
  const caps = new THREE.Group();
  world.add(hemi, sun, sun.target, grid, catcher, sky, caps);
  let environment: THREE.Texture | null = null;

  let built: Built | null = null;
  let dirty = true;
  const invalidate = () => (dirty = true);

  // ---- what the person may change: the look switches over the scene's own, the section, the projection, the camera
  let sceneIndex: number | null = null;
  let override: PageStyle = {};
  let sectionOn = page.sectionsOn;
  let sectionAt = 0;
  /** the floor whose plan is shown (null: no plan); a plan and a section cut are never on together */
  let planAt: number | null = null;
  /** the planes the model is cut by now: the very array the materials hold, so a section can come and go without building the model again */
  const clip: THREE.Plane[] = [];
  /** Parallel was switched on by a view that looks along an axis (so Iso may switch it off again) */
  let autoParallel = false;
  const toPlane = (p: { origin: Vec3; normal: Vec3 }) => new THREE.Plane().setFromNormalAndCoplanarPoint(new THREE.Vector3(...p.normal).normalize(), new THREE.Vector3(...p.origin));
  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
  const sceneNow = (): PageScene | null => (sceneIndex == null ? null : page.scenes[sceneIndex]);
  const look = (): PageStyle => ({ ...styleOf(page, sceneNow()), ...override });

  const syncNear = () => {
    const near = perspectiveNear(persp.position.distanceTo(controls.target));
    if (Math.abs(persp.near - near) > 1e-9) {
      persp.near = near;
      persp.updateProjectionMatrix();
    }
  };
  /** The parallel camera framed like the perspective one at the same distance (as the 3D view does). */
  const syncOrtho = (copyPose: boolean) => {
    if (copyPose) {
      ortho.position.copy(persp.position);
      ortho.quaternion.copy(persp.quaternion);
      ortho.zoom = 1;
    }
    const half = Math.max(ortho.position.distanceTo(controls.target), FIT_RADIUS_FLOOR) * Math.tan(THREE.MathUtils.degToRad(persp.fov / 2));
    const aspect = persp.aspect;
    [ortho.left, ortho.right, ortho.top, ortho.bottom] = [-half * aspect, half * aspect, half, -half];
    ortho.updateProjectionMatrix();
  };
  /** Stand the camera at `pose`, whichever camera is shown. */
  const place = (pose: Pose) => {
    persp.position.copy(pose.position);
    controls.target.copy(pose.target);
    persp.lookAt(pose.target);
    if (camera === ortho) syncOrtho(true);
    else syncNear();
    controls.update();
    invalidate();
  };
  /** Where the camera stands now, as the perspective camera would stand to show the same (a zoomed parallel view is closer). */
  const poseNow = (): Pose => ({ target: controls.target.clone(), position: controls.target.clone().add(camera.position.clone().sub(controls.target).divideScalar(camera === ortho ? Math.max(ortho.zoom, 1e-3) : 1)) });

  /** the box views and Fit frame: the model's, or only what a floor's plan keeps of it (the storeys above are cut away) */
  const modelBox = () => {
    const box = built && !built.box.isEmpty() ? built.box.clone() : new THREE.Box3(new THREE.Vector3(-5, -5, 0), new THREE.Vector3(5, 5, 3));
    const plan = planAt == null ? null : page.plans[planAt];
    if (plan) box.max.z = Math.max(box.min.z, Math.min(box.max.z, plan.origin[2]));
    return box;
  };
  const fit = () => {
    if (!built || built.box.isEmpty()) return;
    const box = modelBox();
    const dist = fitDistance(fitRadius(box.getSize(new THREE.Vector3())), persp.fov);
    const dir = poseNow().position.sub(controls.target).normalize();
    const target = box.getCenter(new THREE.Vector3());
    place({ target, position: target.clone().addScaledVector(dir, dist) });
  };
  const goTo = (c: PageCamera | null) => {
    persp.fov = c?.fov ?? DEFAULT_FOV;
    persp.updateProjectionMatrix();
    if (c) place({ position: new THREE.Vector3(...c.eye), target: new THREE.Vector3(...c.target) });
    else {
      place({ position: ISO_DIRECTION.clone(), target: new THREE.Vector3() });
      fit();
    }
  };

  /** a smooth move of the camera to a pose (at once when the person asked their device for less motion) */
  let move: { from: Pose; to: Pose; at: number } | null = null;
  const moveTo = (to: Pose) => {
    if (reducedMotion.matches) return place(to);
    move = { from: poseNow(), to, at: performance.now() };
    invalidate();
  };
  const stepMove = (now: number) => {
    if (!move) return;
    const t = Math.min((now - move.at) / VIEW_MOVE_MS, 1);
    place(blendPose(move.from, move.to, easeInOut(t)));
    if (t >= 1) move = null;
  };

  const setParallel = (on: boolean) => {
    if (on === (camera === ortho)) return;
    if (on) {
      syncOrtho(true);
      camera = ortho;
    } else {
      // as close as parallel was zoomed: the same size on screen at the target
      persp.position.copy(poseNow().position);
      persp.quaternion.copy(ortho.quaternion);
      camera = persp;
    }
    controls.object = camera;
    controls.update();
    syncControls();
    invalidate();
  };

  // ---- the model, in the look and the cut now
  /** the plane the model is cut by, and its cut when the page carries one: a floor's plan, the saved section the person
   * chose, or else the scene's own cut */
  const cutNow = (): { plane: THREE.Plane; cut: CutAnswer | null } | null => {
    const plan = planAt == null ? null : page.plans[planAt];
    if (plan) return { plane: toPlane(plan), cut: plan.cut };
    const section = sectionOn ? page.sections[sectionAt] : null;
    if (section) return { plane: toPlane(section), cut: section.cut };
    const own = sceneNow()?.section;
    return own ? { plane: toPlane(own), cut: null } : null;
  };
  const clearCaps = () => {
    for (const o of caps.children.splice(0)) {
      o.traverse((c) => {
        const m = c as THREE.Mesh;
        m.geometry?.dispose();
        (m.material as THREE.Material | undefined)?.dispose();
      });
    }
  };
  const applyCut = () => {
    const cut = cutNow();
    clip.length = 0;
    clearCaps();
    if (!cut) return;
    clip.push(cut.plane);
    // the other planes the model was saved cutting by cut with it (several at once); only the chosen one gets a drawn cut
    if (planAt == null && sectionOn) page.sections.forEach((s, i) => i !== sectionAt && s.active && clip.push(toPlane(s)));
    if (cut.cut) caps.add(...sectionCap(cut.cut, cut.plane, { width: stage.clientWidth, height: stage.clientHeight }));
  };

  /** (Re)draw the model in the look now: the scene and the switches over it. The camera stays where it is. */
  const rebuild = () => {
    const style = look();
    if (built) {
      world.remove(built.group);
      built.dispose();
    }
    applyCut();
    built = buildScene(sceneOf(sceneNow()?.picture ?? 0), style, clip);
    world.add(built.group);
    const bg = BACKGROUNDS[style.background ?? "default"];
    renderer.setClearColor(bg.clear, 1);
    grid.visible = bg.grid;
    sky.visible = hasSky(style.background);
    if (hasSky(style.background)) tintSky(sky, style.background);
    renderer.shadowMap.enabled = sun.castShadow = !!style.shadows;
    catcher.visible = !!style.shadows;
    if (style.face === "physical" && !environment) environment = studioEnvironment(renderer);
    world.environment = style.face === "physical" ? environment : null;
    // the studio reflection carries the ambient light, not the sky's
    hemi.intensity = HEMI_INTENSITY * (style.face === "physical" ? PHYSICAL_SKY_SHARE : 1);
    const box = modelBox();
    const groundZ = Math.min(box.min.z, 0) - GROUND_GAP;
    grid.position.z = catcher.position.z = groundZ;
    aimSun(sun, box.getCenter(new THREE.Vector3()), box.getSize(new THREE.Vector3()).length() / 2 + SUN_MARGIN);
    syncControls();
    invalidate();
  };

  /** show the scene `index` of the page (null: the view the window had when it was exported) */
  const show = (index: number | null) => {
    sceneIndex = index;
    override = {};
    autoParallel = false;
    planAt = null;
    const own = sceneNow()?.section;
    // a scene cut by one of the saved planes shows that one, so its section can be turned off and changed like any other
    const same = own ? page.sections.findIndex((s) => planesMatch(s, own)) : -1;
    sectionOn = own ? same >= 0 : page.sectionsOn;
    if (same >= 0) sectionAt = same;
    rebuild();
    setParallel(!!look().parallel);
    goTo(sceneNow()?.camera ?? page.camera);
    buttons.forEach((b, i) => b.setAttribute("aria-pressed", String(i === index)));
  };

  const nav = $("scenes");
  const buttons = page.scenes.map((s, i) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = s.name;
    b.addEventListener("click", () => show(i));
    nav.appendChild(b);
    return b;
  });
  nav.hidden = buttons.length === 0;

  // ---- the controls
  const tools = $("tools");
  const menu = $<HTMLButtonElement>("menu");
  const sectionButton = $<HTMLButtonElement>("section");
  const sectionPick = $<HTMLSelectElement>("section-pick");
  const planButton = $<HTMLButtonElement>("plan");
  const floors = $("floors");
  const chosen = new Set<PageControl>(page.controls);
  // sections and plans are offered only when the model has some
  const offered = (c: PageControl) => chosen.has(c) && (c === "sections" ? page.sections.length > 0 : c === "plan" ? page.plans.length > 0 : true);
  const control = (name: string) => tools.querySelector<HTMLButtonElement>(`button[data-control="${name}"]`)!;
  // what the author left out is not on the page; a group with nothing left goes too
  for (const el of tools.querySelectorAll<HTMLElement>("[data-control]")) el.hidden = !offered(el.dataset.control as PageControl);
  for (const group of tools.querySelectorAll<HTMLElement>(".group")) {
    const items = group.matches("[data-control]") ? [group] : [...group.querySelectorAll<HTMLElement>("[data-control]")];
    group.hidden = items.length > 0 && items.every((el) => el.hidden);
  }
  page.sections.forEach((s, i) => sectionPick.add(new Option(s.name, String(i))));
  sectionPick.hidden = page.sections.length < 2;
  /** a floor's name, as the app's Floors panel calls it: Main, Upper, ... then Floor 6 */
  const floorName = (i: number) => floors.getAttribute(`data-floor-${i + 1}`) ?? (floors.dataset.floorN ?? "").replace("{n}", () => String(i + 1));
  const floorButtons = page.plans.map((_, i) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = floorName(i);
    b.addEventListener("click", () => setPlan(i));
    floors.appendChild(b);
    return b;
  });  /** the switches show what the model is doing now */
  function syncControls() {
    const style = look();
    for (const name of SWITCH_CONTROLS) control(name).setAttribute("aria-pressed", String(name === "parallel" ? camera === ortho : !!style[name]));
    sectionButton.setAttribute("aria-pressed", String(sectionOn));
    sectionPick.value = String(sectionAt);
    planButton.setAttribute("aria-pressed", String(planAt != null));
    floorButtons.forEach((b, i) => b.setAttribute("aria-pressed", String(i === planAt)));
    // the floors to pick from, while a plan shows and there is more than one
    floors.hidden = planAt == null || floorButtons.length < 2;
  }
  const closeMenu = () => {
    tools.classList.remove("open");
    menu.setAttribute("aria-expanded", "false");
  };
  menu.addEventListener("click", () => menu.setAttribute("aria-expanded", String(tools.classList.toggle("open"))));
  renderer.domElement.addEventListener("pointerdown", closeMenu);
  /** Move the camera to a standard view. */
  const lookFrom = (view: StandardView) => {
    // looking straight along an axis only reads true in parallel; Iso takes it back off if it was only for that
    if (isAxisView(view) && camera !== ortho) {
      setParallel(true);
      autoParallel = true;
    } else if (!isAxisView(view) && autoParallel) {
      setParallel(false);
      autoParallel = false;
    }
    moveTo(viewPose(view, modelBox(), persp.fov));
  };
  for (const name of VIEW_CONTROLS) {
    control(name).addEventListener("click", () => {
      lookFrom(name);
      closeMenu();
    });
  }
  /** Show floor `at`'s plan (null: the whole model again). A plan opens looking down; leaving it goes back to Iso. Another
   * floor keeps the camera where the person turned it, so a plan can be looked into from any side. */
  function setPlan(at: number | null) {
    const was = planAt;
    planAt = at;
    if (at != null) sectionOn = false;
    rebuild();
    if (was == null && at != null) lookFrom("top");
    else if (was != null && at == null) lookFrom("iso");
  }
  planButton.addEventListener("click", () => {
    setPlan(planAt == null ? 0 : null);
    // with one floor there is nothing more to pick: the menu has done its job
    if (floorButtons.length < 2) closeMenu();
  });
  for (const name of SWITCH_CONTROLS) {
    control(name).addEventListener("click", () => {
      if (name === "parallel") {
        autoParallel = false;
        return setParallel(camera !== ortho);
      }
      override = { ...override, [name]: !look()[name] };
      rebuild();
    });
  }
  sectionButton.addEventListener("click", () => {
    sectionOn = !sectionOn;
    if (sectionOn) planAt = null;
    rebuild();
  });
  sectionPick.addEventListener("change", () => {
    sectionAt = Number(sectionPick.value);
    sectionOn = true;
    planAt = null;
    rebuild();
  });

  const spin = $<HTMLButtonElement>("spin");
  const setSpin = (on: boolean) => {
    controls.autoRotate = on;
    spin.setAttribute("aria-pressed", String(on));
    invalidate();
  };
  spin.addEventListener("click", () => setSpin(!controls.autoRotate));
  // a person who takes hold of the model has had enough of it turning by itself, or the camera moving on its own
  controls.addEventListener("start", () => {
    move = null;
    setSpin(false);
  });
  $("fit").addEventListener("click", () => {
    fit();
    closeMenu();
  });
  renderer.domElement.addEventListener("dblclick", fit);
  controls.addEventListener("change", invalidate);

  const resize = () => {
    const { clientWidth: w, clientHeight: h } = stage;
    renderer.setSize(w, h);
    persp.aspect = w / Math.max(h, 1);
    persp.updateProjectionMatrix();
    syncOrtho(false);
    // a cut's outlines are as wide as the view is in pixels
    if (clip.length) applyCut();
    invalidate();
  };
  new ResizeObserver(resize).observe(stage);
  resize();

  try {
    show(page.start);
  } catch {
    // drawing it failed after all: take the canvas away again, so the page is as it was
    renderer.domElement.remove();
    renderer.dispose();
    onFail("broken");
    return false;
  }
  setSpin(page.autoRotate);
  const loop = (now: number) => {
    requestAnimationFrame(loop);
    stepMove(now);
    const moved = controls.update();
    if (camera === persp) syncNear();
    if (!dirty && !moved) return;
    dirty = false;
    sky.position.copy(camera.position);
    sky.scale.setScalar(Math.max(camera.near * 10, Math.min(camera.far * 0.5, SKY_MAX)));
    for (const f of built?.figures ?? []) turnToCamera(f.obj, f.facing, camera.position);
    renderer.render(world, camera);
  };
  requestAnimationFrame(loop);
  return true;
}

/** Is `section` the plane `p` (the same way round, in the same place)? */
function planesMatch(section: PageSection, p: { origin: Vec3; normal: Vec3 }): boolean {
  const a = new THREE.Vector3(...section.normal).normalize();
  const b = new THREE.Vector3(...p.normal).normalize();
  const apart = new THREE.Vector3(...section.origin).sub(new THREE.Vector3(...p.origin));
  return a.distanceTo(b) < SAME_PLANE && Math.abs(apart.dot(a)) < SAME_PLANE;
}

