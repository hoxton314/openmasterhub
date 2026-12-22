// Shared UI state: which area and sub-view is open, overlays (palette, first run, new profile),
// the inspector drawer, the modal dialog and the toast queue.

export type Area = 'editor' | 'setups' | 'library' | 'global' | 'settings';
export const AREAS: Area[] = ['editor', 'setups', 'library', 'global', 'settings'];

/**
 * A sub-view inside an area, e.g. `{ view: 'profile-settings', profile: 'Blender' }`,
 * `{ view: 'pages' }`, `{ view: 'setup-detail', setup: 'Work' }`, `{ view: 'integration', id: 'cyberpunk' }`,
 * `{ view: 'audio-groups' }`, `{ view: 'appearance' }`. `null` is the area's main view.
 */
export interface Route {
  view: string;
  [param: string]: string | number | boolean | undefined;
}

export interface DialogSpec {
  title: string;
  body?: string;
  /** Show a text field with this initial value. */
  value?: string;
  placeholder?: string;
  suggestions?: string[];
  ok: string;
  danger?: boolean;
  input: boolean;
  done: (value: string) => void;
}

export type ToastKind = 'info' | 'success' | 'warning' | 'danger';

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface ToastSpec {
  text: string;
  kind?: ToastKind;
  /** One ghost button, e.g. Undo or Details. Running it dismisses the toast. */
  action?: ToastAction;
  /** Milliseconds; 0 keeps it until dismissed. Default 5000 (8000 with an action). */
  timeout?: number;
}

export interface Toast extends Required<Pick<ToastSpec, 'text' | 'kind'>> {
  id: number;
  action?: ToastAction;
  /** Set while it plays its exit animation. */
  leaving?: boolean;
}

/** Where the new-profile flow inserts the profile. */
export interface NewProfileRequest {
  setup?: string;
  /** Position in the setup's list (default: last before the fallback). */
  position?: number;
  /** Id of a profile template to start from (default: the first). */
  template?: string;
}

let nextToast = 1;

const VIEW_KEY = 'omh.canvasView';
function storedView(): '2d' | '3d' {
  try {
    return localStorage.getItem(VIEW_KEY) === '3d' ? '3d' : '2d';
  } catch {
    return '2d';
  }
}
const ORDER_KEY = 'omh.baseOrder';
function storedOrder(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(ORDER_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x) => typeof x === 'string') : [];
  } catch {
    return [];
  }
}
const timers = new Map<number, ReturnType<typeof setTimeout>>();

export const ui = $state({
  area: 'editor' as Area,
  route: null as Route | null,
  /** The last sub-view per area, restored when coming back. */
  routes: {} as Partial<Record<Area, Route | null>>,
  /** Inspector drawer open (windows narrower than 1280 px). */
  drawer: false,
  /** Written by shell/Layout from the window width: ≤1100 px collapses the sidebar, <1280 px makes the inspector a drawer. */
  layout: { sidebarCollapsed: false, inspectorDrawer: false },
  /** Ctrl K command palette. */
  palette: false,
  /** First-run flow (S29). */
  firstRun: false,
  /** New-profile gallery (S19), with where to insert. */
  newProfile: null as NewProfileRequest | null,
  dialog: null as DialogSpec | null,
  toasts: [] as Toast[],
  /** The editor canvas draws the hub flat or in 3D (remembered per machine). */
  canvasView: storedView(),
  /** Nobody has seen the window for a while (`window:idle`, until it is focused): the 3D view is off. */
  windowIdle: false,

  /** Bases (serials) from left to right on the canvas when there are several (remembered per machine). */
  baseOrder: storedOrder(),

  setBaseOrder(order: string[]) {
    ui.baseOrder = order;
    try {
      localStorage.setItem(ORDER_KEY, JSON.stringify(order));
    } catch {
      /* private window: not remembered */
    }
  },

  setCanvasView(v: '2d' | '3d') {
    ui.canvasView = v;
    try {
      localStorage.setItem(VIEW_KEY, v);
    } catch {
      /* private window: not remembered */
    }
  },

  /** Open an area (and optionally a sub-view in it). */
  go(area: Area, route?: Route | null) {
    ui.routes[ui.area] = ui.route;
    ui.area = area;
    ui.route = route === undefined ? (ui.routes[area] ?? null) : route;
    writeHash();
  },

  /** Open a sub-view of the current area; `null` returns to its main view. */
  open(route: Route | null) {
    ui.route = route;
    writeHash();
  },

  openNewProfile(req: NewProfileRequest = {}) {
    ui.newProfile = req;
  },

  ask(spec: Omit<DialogSpec, 'input'>) {
    ui.dialog = { ...spec, value: spec.value ?? '', input: true };
  },

  confirm(spec: Omit<DialogSpec, 'input' | 'done'> & { done: () => void }) {
    ui.dialog = { ...spec, danger: spec.danger ?? true, input: false, done: () => spec.done() };
  },

  /** Show a toast; returns its id. */
  toast(spec: string | ToastSpec): number {
    const s: ToastSpec = typeof spec === 'string' ? { text: spec } : spec;
    const id = nextToast++;
    ui.toasts = [...ui.toasts.filter((t) => t.text !== s.text).slice(-3), { id, text: s.text, kind: s.kind ?? 'info', action: s.action }];
    const timeout = s.timeout ?? (s.action ? 8000 : 5000);
    if (timeout > 0) timers.set(id, setTimeout(() => ui.dismiss(id), timeout));
    return id;
  },

  /** Remove a toast (after a short exit animation). */
  dismiss(id: number) {
    clearTimeout(timers.get(id));
    timers.delete(id);
    const t = ui.toasts.find((x) => x.id === id);
    if (!t || t.leaving) return;
    t.leaving = true;
    setTimeout(() => (ui.toasts = ui.toasts.filter((x) => x.id !== id)), 150);
  },
});

// `#setups` / `#setups/setup-detail?setup=Work` in the URL, so a reload, a design link or a
// window reopened from the tray (which loads the page anew) keeps the place.
export function hashOf(area: Area, route: Route | null): string {
  if (!route) return `#${area}`;
  // Only names and ids: flags such as `tester` are for the moment the view opens.
  const params = new URLSearchParams(Object.entries(route).filter((e): e is [string, string] => e[0] !== 'view' && typeof e[1] === 'string'));
  return `#${area}/${route.view}${params.size ? `?${params}` : ''}`;
}

export function parseHash(hash: string): { area: Area; route: Route | null } | undefined {
  const [path, query] = hash.replace(/^#/, '').split('?', 2);
  const [area, view] = path.split('/');
  if (!(AREAS as string[]).includes(area)) return undefined;
  return { area: area as Area, route: view ? { ...Object.fromEntries(new URLSearchParams(query)), view } : null };
}

function writeHash() {
  if (typeof location === 'undefined') return;
  const hash = hashOf(ui.area, ui.route);
  if (location.hash !== hash) history.replaceState(null, '', hash);
}

function readHash() {
  if (typeof location === 'undefined') return;
  const at = parseHash(location.hash);
  if (at) ({ area: ui.area, route: ui.route } = at);
}
readHash();
