// The hub in 3D (three.js): the GLBs from `tools/hub3d` placed like the 2D canvas places its
// modules, live pictures on the screens, LED colours, fader positions, selection, hover and
// press glows. World units are cells; X right and Z down the screen as in the 2D canvas, Y up.
// Node names and extras are the contract in `tools/hub3d/README.md`.

import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { moduleCtlId } from '../../components/editor/controls';
import { FOOTPRINT, type Matrix } from '../geometry';
import type { ControlRef } from '../model';
import type { ModuleKind } from '../types';
import baseUrl from '../../assets/hub3d/base.glb?url';
import dialUrl from '../../assets/hub3d/dial.glb?url';
import faderUrl from '../../assets/hub3d/fader.glb?url';
import keypadUrl from '../../assets/hub3d/keypad.glb?url';
import knobUrl from '../../assets/hub3d/knob.glb?url';
import rollerUrl from '../../assets/hub3d/roller.glb?url';

const URLS: Record<ModuleKind, string> = { base: baseUrl, keypad: keypadUrl, fader: faderUrl, knob: knobUrl, dial: dialUrl, roller: rollerUrl };

/** One socket cell, metres (the GLBs are in metres). */
const CELL_M = 0.03165;
/** The Base GLB is modelled as it lies in the scans (landscape); the app's vertical frame is
 *  that turned 90° counter-clockwise seen from above. */
const BASE_TURN = Math.PI / 2;
/** The Base's height below its top surface, metres: modules in the tray stand at its foot. */
const BASE_H = 0.013;
const KEY_TRAVEL_MM = 1.2;
const FLASH_MS = 450;
const DEFAULT_LED = '#8f5bff';

export interface ModuleSpec {
  serial: string;
  kind: ModuleKind;
  /** Natural cells → world cells, as from `layoutModules`. */
  matrix: Matrix;
  unknown: boolean;
}

export interface ControlLook {
  /** Picture on the key or dial screen (data URL). */
  picture?: string;
  /** Degrees to turn the picture (previews are drawn upright on screen). */
  pictureTurn: number;
  led?: string;
  /** Fader position 0..100. */
  fader?: number;
  selected: boolean;
  /** Time of the last input (`hub.flashes`). */
  flash?: number;
}

export type Hit = { serial: string; ref?: ControlRef; id?: string };

export type ViewPreset = 'angled' | 'top' | 'front';

/** Where the camera is and what it looks at, in a scene of this size and place. */
export interface Pose {
  preset: ViewPreset;
  position: THREE.Vector3;
  target: THREE.Vector3;
  centre: THREE.Vector3;
  radius: number;
}

interface Control {
  id: string;
  ref: ControlRef;
  serial: string;
  node: THREE.Object3D;
  rest: THREE.Vector3;
  /** Materials that glow for selection, hover and presses. */
  glow: THREE.MeshStandardMaterial[];
  screen?: { mesh: THREE.Mesh; original: THREE.Material | THREE.Material[]; url?: string; turn?: number; tex?: THREE.Texture; mat?: THREE.MeshBasicMaterial };
  led?: THREE.MeshStandardMaterial[];
  /** A fader's slot light: lit from the slot's user end up to the cap (`length_mm` is all of it). */
  meter?: { node: THREE.Object3D; length: number };
  /** Accent outline on top of the control, for selection and hover. */
  frame: THREE.Mesh<THREE.ShapeGeometry, THREE.MeshBasicMaterial>;
  travel?: number;
  /** Degrees its picture is turned (`ControlLook.pictureTurn`): where its top right corner is. */
  turn: number;
  selected: boolean;
  hovered: boolean;
  flash?: number;
  seen?: boolean;
  flashStart: number;
}

interface Placed {
  spec: ModuleSpec;
  group: THREE.Group;
  glow: THREE.MeshStandardMaterial[];
  baseLeds: THREE.MeshStandardMaterial[];
}

const loader = new GLTFLoader();
const models = new Map<ModuleKind, Promise<THREE.Group>>();

function model(kind: ModuleKind): Promise<THREE.Group> {
  let p = models.get(kind);
  if (!p) {
    p = loader.loadAsync(URLS[kind]).then((g) => g.scene);
    p.catch(() => models.delete(kind));
    models.set(kind, p);
  }
  return p;
}

/** Start loading every model (e.g. when the 3D view is about to open). */
export const preload = () => Promise.all((Object.keys(URLS) as ModuleKind[]).map(model));

const refOf = (u: Record<string, unknown>): ControlRef | undefined => {
  switch (u.control) {
    case 'key':
    case 'knob':
    case 'fader':
      return { kind: u.control, index: Number(u.index) };
    case 'roller':
      return { kind: 'roller', side: u.side === 'right' ? 'right' : 'left' };
    case 'dial':
      return { kind: 'dial' };
  }
  return undefined;
};
const idOf = (serial: string, r: ControlRef) => moduleCtlId(serial, r);

/** Any CSS colour → THREE.Color (via a canvas, so oklch() and friends work too). */
function cssColor(css: string, fallback: string): THREE.Color {
  const c = document.createElement('canvas').getContext('2d');
  if (!c || !css.trim()) return new THREE.Color(fallback);
  c.fillStyle = fallback;
  c.fillStyle = css.trim();
  c.fillRect(0, 0, 1, 1);
  const [r, g, b] = c.getImageData(0, 0, 1, 1).data;
  return new THREE.Color().setRGB(r / 255, g / 255, b / 255, THREE.SRGBColorSpace);
}

export class HubView3D {
  readonly renderer: THREE.WebGLRenderer;
  private scene = new THREE.Scene();
  private camera = new THREE.PerspectiveCamera(28, 1, 0.05, 200);
  private controls: OrbitControls;
  private world = new THREE.Group();
  private ground: THREE.Mesh;
  private sun: THREE.DirectionalLight;
  private placed = new Map<string, Placed>();
  private ctls = new Map<string, Control>();
  private moduleSel?: string;
  private hoverId?: string;
  private hoverModule?: string;
  private accent = new THREE.Color('#6d72ff');
  private dirty = true;
  private raf = 0;
  private gen = 0;
  private raycaster = new THREE.Raycaster();
  private centre = new THREE.Vector3();
  private radius = 0;
  private preset: ViewPreset = 'angled';
  /** Where OrbitControls put its key listener (the canvas is already detached in `dispose`). */
  private doc: Node;
  /** Called after the camera moved or the scene changed (to re-project markers). */
  onchange?: () => void;

  /** `start`: the camera to begin with instead of the angled preset, if the modules still lie the same. */
  constructor(private canvas: HTMLCanvasElement, private start?: Pose) {
    this.renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: 'low-power' });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    this.renderer.setClearColor(0x000000, 0);
    this.renderer.toneMapping = THREE.AgXToneMapping;
    this.renderer.toneMappingExposure = 1.0;
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    // The shadow only changes when something moves (`relight`), not when the camera does.
    this.renderer.shadowMap.autoUpdate = false;

    const pmrem = new THREE.PMREMGenerator(this.renderer);
    this.scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
    this.scene.environmentIntensity = 0.08;
    pmrem.dispose();

    this.sun = new THREE.DirectionalLight(0xffffff, 2.2);
    this.sun.castShadow = true;
    this.sun.shadow.mapSize.set(2048, 2048);
    this.sun.shadow.bias = -0.0004;
    this.sun.shadow.normalBias = 0.01;
    this.sun.shadow.radius = 6;
    this.scene.add(this.sun, this.sun.target, new THREE.HemisphereLight(0xdde3ff, 0x101014, 0.6));

    this.ground = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.ShadowMaterial({ opacity: 0.28 }));
    this.ground.rotation.x = -Math.PI / 2;
    this.ground.receiveShadow = true;
    this.scene.add(this.ground, this.world);

    this.doc = canvas.getRootNode();
    this.controls = new OrbitControls(this.camera, canvas);
    this.controls.enableDamping = true;
    this.controls.dampingFactor = 0.12;
    this.controls.enablePan = true;
    this.controls.screenSpacePanning = true;
    this.controls.maxPolarAngle = Math.PI * 0.47;
    this.controls.addEventListener('change', () => this.touch());
    this.loop();
    // For poking at the scene from devtools.
    if (import.meta.env.DEV) (window as unknown as { hub3d: HubView3D }).hub3d = this;
  }

  private touch() {
    this.dirty = true;
  }

  /** Something that casts a shadow moved: draw the shadow map again with the next frame. */
  private relight() {
    this.renderer.shadowMap.needsUpdate = true;
    this.dirty = true;
  }

  setAccent(css: string) {
    this.accent = cssColor(css, '#6d72ff');
    this.refreshGlow();
  }

  /** Place the modules; resolves when their models are in the scene. */
  async setModules(specs: ModuleSpec[]): Promise<void> {
    const gen = ++this.gen;
    const key = (s: ModuleSpec) => `${s.kind}|${s.matrix.join(',')}|${s.unknown}`;
    const want = new Map(specs.map((s) => [s.serial, s]));
    let changed = false;
    for (const [serial, p] of this.placed) {
      const s = want.get(serial);
      if (!s || key(s) !== key(p.spec)) (this.remove(serial), (changed = true));
    }
    const added = await Promise.all(specs.filter((s) => !this.placed.has(s.serial)).map(async (s) => [s, await model(s.kind)] as const));
    if (gen !== this.gen) return;
    for (const [s, gltf] of added) this.add(s, gltf);
    const first = this.radius === 0;
    this.frameScene();
    if (first && this.start && this.start.radius === this.radius && this.start.centre.equals(this.centre)) {
      this.preset = this.start.preset;
      this.camera.position.copy(this.start.position);
      this.controls.target.copy(this.start.target);
      this.controls.update();
    } else if (first) this.view('angled', false);
    else if (changed || added.length) this.view(this.preset);
    this.touch();
    this.onchange?.();
  }

  private remove(serial: string) {
    const p = this.placed.get(serial);
    if (!p) return;
    this.world.remove(p.group);
    // Geometries are shared with the cached models: disposing frees their buffers in this
    // renderer (and lets go of it); whoever still draws them uploads them again.
    p.group.traverse((o) => {
      if (!(o instanceof THREE.Mesh)) return;
      o.geometry.dispose();
      for (const m of [o.material].flat()) m.dispose();
    });
    for (const [id, c] of this.ctls) {
      if (c.serial !== serial) continue;
      c.screen?.tex?.dispose();
      c.screen?.mat?.dispose();
      for (const m of [c.screen?.original ?? []].flat()) m.dispose();
      this.ctls.delete(id);
    }
    this.placed.delete(serial);
  }

  private add(spec: ModuleSpec, gltf: THREE.Group) {
    const [w, h] = FOOTPRINT[spec.kind];
    const [a, b, c, d, e, f] = spec.matrix;
    const group = new THREE.Group();
    group.matrixAutoUpdate = false;
    group.matrix.set(a, 0, c, e, 0, 1, 0, 0, b, 0, d, f, 0, 0, 0, 1);
    group.userData.serial = spec.serial;
    const inner = new THREE.Group();
    inner.position.set(w / 2, spec.unknown ? -BASE_H / CELL_M : 0, h / 2);
    inner.scale.setScalar(1 / CELL_M);
    if (spec.kind === 'base') inner.rotation.y = BASE_TURN;
    const root = gltf.clone(true);
    inner.add(root);
    group.add(inner);

    // Own materials per module, so colours and glows stay independent.
    const own = new Map<THREE.Material, THREE.Material>();
    const glow: THREE.MeshStandardMaterial[] = [];
    const baseLeds: THREE.MeshStandardMaterial[] = [];
    root.traverse((o) => {
      if (!(o instanceof THREE.Mesh)) return;
      o.castShadow = true;
      o.receiveShadow = true;
      const mats = [o.material].flat().map((m: THREE.Material) => {
        let m2 = own.get(m);
        if (!m2) own.set(m, (m2 = m.clone()));
        return m2;
      });
      o.material = Array.isArray(o.material) ? mats : mats[0];
      for (const m of mats) {
        if (!(m instanceof THREE.MeshStandardMaterial)) continue;
        m.userData.emissive0 = m.emissive.clone();
        m.userData.intensity0 = m.emissiveIntensity;
        if (m.name === 'module_body' || m.name === 'hub_body') glow.push(m);
        // Clear caps as a thin glossy veil rather than refractive glass, so the pictures under
        // them stay sharp (and no transmission pass is needed).
        if (m.name === 'key_cap' && m instanceof THREE.MeshPhysicalMaterial) {
          m.transmission = 0;
          m.transparent = true;
          m.opacity = 0.14;
          m.depthWrite = false;
          m.envMapIntensity = 0.6;
        }
        if (m.name === 'base_led_edge' || m.name === 'hub_logo_window') baseLeds.push(m);
      }
    });
    // The key caps are clear; let shadows through them.
    root.traverse((o) => {
      if (o instanceof THREE.Mesh && [o.material].flat().some((m) => m.name === 'key_cap')) o.castShadow = false;
    });

    root.traverse((o) => {
      const ref = refOf(o.userData);
      if (!ref) return;
      const id = idOf(spec.serial, ref);
      const prev = this.ctls.get(id);
      // The dial has two nodes (ring and glass): the ring moves, the glass only glows.
      if (prev && prev.serial === spec.serial) {
        this.collectGlow(o, prev.glow);
        return;
      }
      const ctl: Control = { id, ref, serial: spec.serial, node: o, rest: o.position.clone(), glow: [], frame: this.frame(o, ref), turn: 0, selected: false, hovered: false, flashStart: 0 };
      this.collectGlow(o, ctl.glow);
      if (ref.kind === 'fader') ctl.travel = Number(o.userData.travel_mm) || 27;
      const screenName = ref.kind === 'key' ? `${o.name}_screen` : ref.kind === 'dial' ? 'dial_screen' : undefined;
      const screen = screenName ? (root.getObjectByName(screenName) as THREE.Mesh | undefined) : undefined;
      if (screen) ctl.screen = { mesh: screen, original: screen.material };
      const ledName = ref.kind === 'knob' || ref.kind === 'fader' ? `${o.name}_led` : undefined;
      const led = ledName ? (root.getObjectByName(ledName) as THREE.Mesh | undefined) : undefined;
      if (led && ref.kind === 'fader' && Number(led.userData.length_mm)) ctl.meter = { node: led, length: Number(led.userData.length_mm) };
      if (led) {
        // Each ring or strip gets its own colour.
        const mats = [led.material].flat().map((m: THREE.Material) => m.clone());
        led.material = Array.isArray(led.material) ? mats : mats[0];
        ctl.led = mats.filter((m): m is THREE.MeshStandardMaterial => m instanceof THREE.MeshStandardMaterial);
      }
      this.ctls.set(id, ctl);
    });

    this.world.add(group);
    this.placed.set(spec.serial, { spec, group, glow, baseLeds });
  }

  /** A flat outline just above the control (rounded square, or a ring for knobs and the dial), in its local mm. */
  private frame(node: THREE.Object3D, ref: ControlRef) {
    node.updateWorldMatrix(true, true);
    const inv = node.matrixWorld.clone().invert();
    const box = new THREE.Box3();
    node.traverse((x) => {
      if (!(x instanceof THREE.Mesh)) return;
      x.geometry.computeBoundingBox();
      box.union(x.geometry.boundingBox!.clone().applyMatrix4(new THREE.Matrix4().multiplyMatrices(inv, x.matrixWorld)));
    });
    const c = box.getCenter(new THREE.Vector3());
    const [w, d] = [box.max.x - box.min.x, box.max.z - box.min.z];
    const [pad, line] = [1.6, 1.1];
    const shape = new THREE.Shape();
    const hole = new THREE.Path();
    if (ref.kind === 'knob' || ref.kind === 'dial') {
      const r = Math.max(w, d) / 2 + pad;
      shape.absarc(0, 0, r + line, 0, Math.PI * 2, false);
      hole.absarc(0, 0, r, 0, Math.PI * 2, true);
    } else {
      const rect = (p: THREE.Path, hw: number, hd: number, r: number, cw: boolean) => {
        const pts: [number, number, number][] = [[hw - r, hd - r, 0], [-hw + r, hd - r, Math.PI / 2], [-hw + r, -hd + r, Math.PI], [hw - r, -hd + r, Math.PI * 1.5]];
        if (cw) pts.reverse();
        for (const [x, y, a] of pts) p.absarc(x, y, r, cw ? a + Math.PI / 2 : a, cw ? a : a + Math.PI / 2, cw);
        p.closePath();
      };
      rect(shape, w / 2 + pad + line, d / 2 + pad + line, 3 + line, false);
      rect(hole, w / 2 + pad, d / 2 + pad, 3, true);
    }
    shape.holes.push(hole);
    const mesh = new THREE.Mesh(new THREE.ShapeGeometry(shape, 24), new THREE.MeshBasicMaterial({ color: this.accent, transparent: true, depthTest: false, toneMapped: false }));
    // Shape XY → local XZ (−Y of the shape is +Z, the screen's down).
    mesh.rotation.x = -Math.PI / 2;
    mesh.position.set(c.x, box.max.y + 0.3, c.z);
    mesh.renderOrder = 10;
    mesh.visible = false;
    mesh.raycast = () => {};
    node.add(mesh);
    return mesh;
  }

  /** The control's own copies of its materials (caps share them with the chassis or each other). */
  private collectGlow(o: THREE.Object3D, into: THREE.MeshStandardMaterial[]) {
    o.traverse((x) => {
      if (!(x instanceof THREE.Mesh) || x.name.endsWith('_screen') || x.name.endsWith('_led')) return;
      const mats = [x.material].flat().map((m: THREE.Material) => {
        if (!(m instanceof THREE.MeshStandardMaterial)) return m;
        const m2 = m.clone();
        m2.userData = { ...m.userData, emissive0: m.emissive.clone() };
        into.push(m2);
        return m2;
      });
      x.material = Array.isArray(x.material) ? mats : mats[0];
    });
  }

  /** Fit the camera limits and shadow to what is in the scene. */
  private frameScene() {
    this.world.updateMatrixWorld(true);
    const box = new THREE.Box3().setFromObject(this.world);
    if (box.isEmpty()) return;
    box.getCenter(this.centre);
    this.radius = box.getSize(new THREE.Vector3()).length() / 2;
    const floor = box.min.y - 0.002;
    this.ground.position.set(this.centre.x, floor, this.centre.z);
    this.ground.scale.setScalar(this.radius * 6);
    this.sun.position.set(this.centre.x - this.radius * 0.6, this.radius * 3, this.centre.z - this.radius * 1.2);
    this.sun.target.position.copy(this.centre);
    const cam = this.sun.shadow.camera;
    cam.left = cam.bottom = -this.radius * 1.4;
    cam.right = cam.top = this.radius * 1.4;
    cam.near = 0.1;
    cam.far = this.radius * 8;
    cam.updateProjectionMatrix();
    this.relight();
    this.controls.minDistance = this.radius * 1.2;
    this.controls.maxDistance = this.radius * 6;
  }

  /** The camera now, once the modules are in the scene. */
  pose(): Pose | undefined {
    if (!this.radius) return undefined;
    return { preset: this.preset, position: this.camera.position.clone(), target: this.controls.target.clone(), centre: this.centre.clone(), radius: this.radius };
  }

  /** Move the camera to a preset. */
  view(preset: ViewPreset, smooth = true) {
    this.preset = preset;
    const polar = preset === 'top' ? 0.0001 : preset === 'front' ? 1.25 : 0.62;
    const fov = THREE.MathUtils.degToRad(this.camera.fov);
    const fit = Math.max(1, 1 / Math.max(this.camera.aspect, 0.01));
    const dist = (this.radius / Math.sin(fov / 2)) * fit * 0.92;
    const to = new THREE.Vector3(0, Math.cos(polar), Math.sin(polar)).multiplyScalar(dist).add(this.centre);
    if (!smooth) {
      this.camera.position.copy(to);
      this.controls.target.copy(this.centre);
      this.controls.update();
      this.touch();
      return;
    }
    const from = this.camera.position.clone();
    const fromT = this.controls.target.clone();
    const t0 = performance.now();
    const step = () => {
      const k = Math.min(1, (performance.now() - t0) / 450);
      const e = 1 - Math.pow(1 - k, 3);
      this.camera.position.lerpVectors(from, to, e);
      this.controls.target.lerpVectors(fromT, this.centre, e);
      this.controls.update();
      this.touch();
      if (k < 1) requestAnimationFrame(step);
    };
    step();
  }

  resize(w: number, h: number) {
    if (!w || !h) return;
    this.renderer.setSize(w, h, false);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    this.touch();
    this.onchange?.();
  }

  /** Apply what a control shows and its state. */
  setControl(id: string, look: ControlLook) {
    const c = this.ctls.get(id);
    if (!c) return;
    if (c.screen) this.setPicture(c, look.picture, look.pictureTurn);
    if (c.led) {
      const col = new THREE.Color(look.led || DEFAULT_LED);
      for (const m of c.led) {
        m.color.copy(col).multiplyScalar(0.3);
        m.emissive.copy(col);
        m.userData.emissive0 = col.clone();
      }
    }
    if (c.ref.kind === 'fader' && c.travel) {
      const off = -((look.fader ?? 50) / 100 - 0.5) * c.travel;
      if (c.node.position.z !== c.rest.z + off) this.relight();
      c.node.position.z = c.rest.z + off;
      if (c.meter) {
        // Strip origin at the slot's user end (+Z in glTF), running towards −Z.
        const lit = c.meter.node.position.z - c.node.position.z;
        c.meter.node.scale.z = THREE.MathUtils.clamp(lit / c.meter.length, 0.001, 1);
      }
    }
    // A new input time plays the press glow; the one seen when the control appears does not.
    if (look.flash !== c.flash) {
      if (c.seen && look.flash) c.flashStart = performance.now();
      c.flash = look.flash;
    }
    c.seen = true;
    if (c.turn !== look.pictureTurn) this.onchange?.();
    c.turn = look.pictureTurn;
    c.selected = look.selected;
    this.refreshGlow();
    this.touch();
  }

  setBaseLed(css: string | undefined) {
    const col = new THREE.Color(css || DEFAULT_LED);
    for (const p of this.placed.values())
      for (const m of p.baseLeds) {
        if (m.name === 'hub_logo_window') continue;
        m.emissive.copy(col);
        m.userData.emissive0 = col.clone();
      }
    this.touch();
  }

  setModuleSelection(serial: string | undefined) {
    this.moduleSel = serial;
    this.refreshGlow();
    this.touch();
  }

  private setPicture(c: Control, url: string | undefined, turn: number) {
    const s = c.screen!;
    if (s.url === url && s.turn === turn) return;
    s.url = url;
    s.turn = turn;
    if (!url) {
      s.mesh.material = s.original;
      s.tex?.dispose();
      s.tex = undefined;
      return;
    }
    const img = new Image();
    img.onload = () => {
      if (s.url !== url || s.turn !== turn) return;
      const tex = new THREE.Texture(img);
      tex.colorSpace = THREE.SRGBColorSpace;
      tex.flipY = false;
      tex.anisotropy = 4;
      tex.center.set(0.5, 0.5);
      tex.rotation = THREE.MathUtils.degToRad(-turn);
      tex.needsUpdate = true;
      s.mat ??= new THREE.MeshBasicMaterial({ toneMapped: false });
      s.mat.map = tex;
      s.mat.needsUpdate = true;
      s.mesh.material = s.mat;
      s.tex?.dispose();
      s.tex = tex;
      this.touch();
    };
    img.src = url;
  }

  private refreshGlow() {
    const set = (m: THREE.MeshStandardMaterial, k: number) => {
      const base = m.userData.emissive0 as THREE.Color | undefined;
      if (k <= 0) {
        if (base) m.emissive.copy(base);
        m.emissiveIntensity = (m.userData.intensity0 as number | undefined) ?? 1;
        return;
      }
      m.emissive.copy(this.accent);
      m.emissiveIntensity = k;
    };
    const now = performance.now();
    for (const p of this.placed.values()) {
      const k = this.moduleSel === p.spec.serial ? 0.12 : this.hoverModule === p.spec.serial && !this.hoverId ? 0.035 : 0;
      for (const m of p.glow) set(m, k);
    }
    for (const c of this.ctls.values()) {
      const t = (now - c.flashStart) / FLASH_MS;
      const flash = t >= 0 && t < 1 ? 1 - t : 0;
      const k = Math.max(c.selected ? 0.25 : c.hovered ? 0.1 : 0, flash * 0.9);
      for (const m of c.glow) set(m, k);
      const ring = Math.max(c.selected ? 1 : c.hovered ? 0.45 : 0, flash);
      c.frame.visible = ring > 0;
      c.frame.material.color.copy(this.accent);
      c.frame.material.opacity = ring;
      if (c.ref.kind === 'key') {
        const y = c.rest.y - flash * KEY_TRAVEL_MM;
        if (c.node.position.y !== y) this.relight();
        c.node.position.y = y;
      }
    }
  }

  private animating() {
    const now = performance.now();
    for (const c of this.ctls.values()) if (now - c.flashStart < FLASH_MS + 32) return true;
    return false;
  }

  private loop = () => {
    this.raf = requestAnimationFrame(this.loop);
    const moved = this.controls.update();
    const anim = this.animating();
    if (anim) this.refreshGlow();
    if (!this.dirty && !moved && !anim) return;
    if (moved || this.dirty) this.onchange?.();
    this.dirty = false;
    this.renderer.render(this.scene, this.camera);
  };

  /** What is under a point of the canvas (client coordinates). */
  pick(x: number, y: number): Hit | undefined {
    const r = this.canvas.getBoundingClientRect();
    const ndc = new THREE.Vector2(((x - r.left) / r.width) * 2 - 1, -((y - r.top) / r.height) * 2 + 1);
    this.raycaster.setFromCamera(ndc, this.camera);
    const hit = this.raycaster.intersectObject(this.world, true)[0];
    if (!hit) return undefined;
    let ref: ControlRef | undefined;
    for (let o: THREE.Object3D | null = hit.object; o; o = o.parent) {
      ref ??= refOf(o.userData);
      if (typeof o.userData.serial === 'string') return ref ? { serial: o.userData.serial, ref, id: idOf(o.userData.serial, ref) } : { serial: o.userData.serial };
    }
    return undefined;
  }

  setHover(hit: Hit | undefined) {
    const id = hit?.id;
    if (id === this.hoverId && hit?.serial === this.hoverModule) return;
    if (this.hoverId) {
      const c = this.ctls.get(this.hoverId);
      if (c) c.hovered = false;
    }
    this.hoverId = id;
    this.hoverModule = hit?.serial;
    if (id) {
      const c = this.ctls.get(id);
      if (c) c.hovered = true;
    }
    this.refreshGlow();
    this.touch();
  }

  /** Screen position (px in the canvas) of a control: its centre, and its top right corner on screen. */
  project(id: string): { cx: number; cy: number; rx: number; ty: number; behind: boolean } | undefined {
    const c = this.ctls.get(id);
    if (!c) return undefined;
    // What the eye takes for the control: a key's picture (its clear cap is wider), and never
    // the selection outline, which is wider still and there even when hidden.
    const what = c.ref.kind === 'key' && c.screen ? c.screen.mesh : c.node;
    what.updateWorldMatrix(true, true);
    const w = this.canvas.clientWidth;
    const h = this.canvas.clientHeight;
    // Its box in its own frame (X right, Y up, Z towards the user).
    const inv = new THREE.Matrix4().copy(what.matrixWorld).invert();
    const m = new THREE.Matrix4();
    const box = new THREE.Box3();
    const part = new THREE.Box3();
    what.traverse((x) => {
      if (!(x instanceof THREE.Mesh) || x === c.frame) return;
      if (!x.geometry.boundingBox) x.geometry.computeBoundingBox();
      box.union(part.copy(x.geometry.boundingBox!).applyMatrix4(m.multiplyMatrices(inv, x.matrixWorld)));
    });
    // The marker sits on the top right corner of the control as its picture has it, and stays
    // on that corner however the view is turned (as the picture does).
    const t = THREE.MathUtils.degToRad(-c.turn);
    const [right, down] = [Math.cos(t) + Math.sin(t), Math.sin(t) - Math.cos(t)];
    const v = new THREE.Vector3(right > 0 ? box.max.x : box.min.x, box.max.y, down > 0 ? box.max.z : box.min.z);
    v.applyMatrix4(what.matrixWorld).project(this.camera);
    const [rx, ty] = [((v.x + 1) / 2) * w, ((1 - v.y) / 2) * h];
    box.getCenter(v).applyMatrix4(what.matrixWorld).project(this.camera);
    return { cx: ((v.x + 1) / 2) * w, cy: ((1 - v.y) / 2) * h, rx, ty, behind: v.z > 1 };
  }

  dispose() {
    cancelAnimationFrame(this.raf);
    this.gen++;
    this.onchange = undefined;
    this.controls.dispose();
    // OrbitControls looks its document up again through the canvas, which has left the page by
    // now: without this its listener stays on the document and holds the whole view.
    const orbit = this.controls as unknown as { _interceptControlDown: EventListener };
    this.doc.removeEventListener('keydown', orbit._interceptControlDown, { capture: true });
    for (const serial of [...this.placed.keys()]) this.remove(serial);
    this.scene.environment?.dispose();
    this.sun.shadow.dispose();
    this.ground.geometry.dispose();
    (this.ground.material as THREE.Material).dispose();
    this.renderer.dispose();
    // Give the GPU memory back now: a canvas waiting for the garbage collector keeps its context.
    this.renderer.forceContextLoss();
    collectSoon();
  }
}

/** WebKit frees a lost context only when the garbage collector finds its canvas, which can take
 *  minutes in a quiet page. Large buffers dropped at once (never touched, so they cost no memory)
 *  make it run, after the view's component is gone; more than once, as one run may look at new
 *  objects only. */
function collectSoon() {
  for (const s of [1, 2, 4, 6, 8]) {
    setTimeout(() => {
      for (let i = 0; i < 16; i++) new ArrayBuffer(64 << 20);
    }, s * 1000);
  }
}
