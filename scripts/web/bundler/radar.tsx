import { useLayoutEffect, useRef, useState, type PointerEvent } from "react";
import { createRoot } from "react-dom/client";
import { createPortal } from "react-dom";
import { Voice } from "./voice";
import {
  PanelsTopLeft,
  Radio,
  Globe,
  Columns2,
  LayoutGrid,
  ArrowLeftRight,
  ChartLine,
  TriangleAlert,
  Play,
  Antenna,
  PaintBucket,
  Layers,
  Map,
  VectorSquare,
  MapPin,
  Palette,
  CloudSun,
  Settings,
  PencilRuler,
  Compass,
  MonitorPlay,
  SlidersHorizontal,
  GripVertical,
  ChevronUp,
  ChevronDown,
  ChevronRight,
  Eye,
  EyeOff,
  Undo2,
  Redo2,
  RotateCcw,
  FolderOpen,
  LayoutDashboard,
  Library,
  Smartphone,
  X,
  Check,
} from "lucide-react";
import { opensTemplate, rememberTemplate } from "./dock-preference";
import type { RadarDock, WorkspaceTarget } from "./dock";
import css from "./radar.css";
import { ThemePicker, broadcastLink } from "./themes";
import { National, NationalStore } from "./national";
import { Arrangement, ArrangeOverlay, copySuffix } from "./arrange";

type Details = {
  city?: string;
  point: [number, number];
  places: [string, string][];
  alertTotal: number;
  speaking: boolean;
  bulletins: [string, string, string, number[], string, string | null, string][];
  overlays: boolean[];
  layers: boolean[];
  span: [string | null, string | null];
  opacity: number;
  pins: number[];
  source: string;
  tilt: string;
  filter: string;
  age: string;
  status: string;
  live: boolean;
  speed: number;
  raised: boolean;
  bearing: number;
  pin: string | null;
  picking: boolean;
  warnings: [number | null, string, string];
  locating: boolean;
  legend: [number, number, string, string] | null;
  alertsOpen: boolean;
  replayOpen: boolean;
};
type Scan = {
  details?: Details;
  site: string;
  product: string;
  time: string;
  playing: boolean;
  index: number;
  count: number;
};

// Only data-dependent controls subscribe. The map's render loop never
// drives the docking tree, even when replay is running at high frame rates.
export class ScanStore {
  private value: Scan = { site: "", product: "", time: "", playing: false, index: 0, count: 0 };
  private listeners = new Set<() => void>();
  read = () => this.value;
  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  };
  private metadata = "";
  scan = (
    site: string,
    product: string,
    time: string,
    playing: boolean,
    index: number,
    count: number,
    info: string,
  ) => {
    const v = this.value;
    if (
      site === v.site &&
      product === v.product &&
      time === v.time &&
      playing === v.playing &&
      index === v.index &&
      count === v.count &&
      info === this.metadata
    )
      return;
    this.value = {
      site,
      product,
      time,
      playing,
      index,
      count,
      details: info === this.metadata ? v.details : JSON.parse(info),
    };
    this.metadata = info;
    this.listeners.forEach((fn) => fn());
  };
}

// IDs follow ToolbarKey::DEFAULT_PINS. Hidden items are still available in More.
const tools = [
  { icon: Layers, label: "Layers", hint: "Satellite, observations and forecast models" },
  { icon: Map, label: "MRMS", hint: "Toggle the combined MRMS radar image" },
  { icon: VectorSquare, label: "SPC", name: "SPC outlook", hint: "Toggle the severe weather outlook" },
  { icon: MapPin, label: "Places", hint: "Search or open a saved location" },
  { icon: Palette, label: "Map & colors", hint: "Basemap, radar colors and warning styles" },
  { icon: CloudSun, label: "Forecast", name: "Forecast tools", hint: "Local forecasts and outdoor planning" },
  { icon: Settings, label: "Settings", name: "Controls", hint: "Playback, layout and radar preferences" },
  { icon: PencilRuler, label: "Map tools", hint: "Measure distance or draw a track" },
  { icon: Compass, label: "Field mode", hint: "GPS tracking, routes and offline maps" },
  { icon: MonitorPlay, label: "Broadcast", hint: "Open Broadcast Mode in a new tab" },
];
const defaults = tools.map((_, id) => id);
const views = [
  { label: "Radar", icon: Radio, hint: "Show one radar station" },
  { label: "National", icon: Globe, hint: "Combined US radar and forecasts" },
  { label: "Dual", icon: Columns2, hint: "Compare two products side by side" },
  { label: "Quad", icon: LayoutGrid, hint: "Compare four products in a grid" },
  { label: "Wipe", icon: ArrowLeftRight, hint: "Drag a divider between products" },
];
const parts = [
  { label: "Station", icon: Antenna },
  { label: "Warnings", icon: TriangleAlert },
  { label: "Playback", icon: Play },
  { label: "Color scale", icon: PaintBucket },
];
type ViewBar = {
  x: number;
  y: number;
  width: number;
  height: number;
  scale: number;
  count: number;
  current: number;
};
type OpenWorkspace = (target?: WorkspaceTarget) => void;
function Navigation({
  bar,
  select,
  a,
  edit,
}: {
  bar: ViewBar;
  select: Dispatch;
  a: Arrangement;
  edit: OpenWorkspace;
}) {
  const { x, y, width, height, scale, count, current } = bar;
  const stacked = width / count < 91;
  const lift = useLift(a, edit);
  return (
    <nav
      className="rr-views"
      aria-label="Radar views"
      style={{ left: x, top: y, width, height, zoom: scale }}
    >
      {views.slice(0, count).map(({ label, icon: Icon, hint }, i) => (
        <button
          key={label}
          {...lift(label, false)}
          aria-label={label}
          aria-pressed={i === current}
          title={hint}
          style={{ ...a.style(label), flexDirection: stacked ? "column" : "row", gap: stacked ? 2 : 6 }}
          onClick={() => select(i)}
        >
          <Icon size={18} />
          {width / count >= (label === "National" ? 56 : 41) && label}
        </button>
      ))}
    </nav>
  );
}
const links = [
  {
    action: "layout",
    label: "Map profile",
    hint: "Save or import a full-map configuration",
    icon: LayoutDashboard,
  },
  { action: "saved", label: "Saved layouts", hint: "Templates and personal layouts", icon: FolderOpen },
  { action: "library", label: "Tool library", hint: "Build custom tool sets and tabs", icon: Library },
  { action: "touch", label: "Touch layout", hint: "Arrange mobile controls", icon: Smartphone },
];
type Ribbon = {
  x: number;
  y: number;
  width: number;
  height: number;
  edit: number;
  editWidth: number;
  scale: number;
  buttons: number[];
};
type Draft = { pins: number[]; layout: string; name: string; custom: boolean; move?: [number, number] };
type Dispatch = (id: number) => void;
type Customize = (action: string, pins: Uint8Array) => void;

function reorder(pins: number[], from: number, to: number) {
  const next = [...pins];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

// Pointer capture keeps mouse, stylus and touch on the same path, even over the map.
function useReorder(horizontal: boolean, drop: (from: number, to: number) => void) {
  const [drag, setDrag] = useState<{ from: number; to: number } | null>(null);
  const start = useRef<{ id: number; from: number; pos: number; to: number; moved: boolean } | null>(null);
  const suppress = useRef(false);
  const position = (e: PointerEvent) => (horizontal ? e.clientX : e.clientY);
  const cancel = () => {
    if (start.current?.moved) suppress.current = true;
    start.current = null;
    setDrag(null);
  };
  useLayoutEffect(() => {
    const reset = () => {
      start.current = null;
      setDrag(null);
    };
    window.addEventListener("blur", reset);
    return () => window.removeEventListener("blur", reset);
  }, []);
  function handle(from: number) {
    return {
      onPointerDown(e: PointerEvent<HTMLElement>) {
        if (!e.isPrimary || e.button !== 0) return;
        suppress.current = false;
        start.current = { id: e.pointerId, from, pos: position(e), to: from, moved: false };
        e.currentTarget.setPointerCapture(e.pointerId);
      },
      onPointerMove(e: PointerEvent<HTMLElement>) {
        const s = start.current;
        if (!s || s.id !== e.pointerId || (!s.moved && Math.abs(position(e) - s.pos) < 6)) return;
        s.moved = true;
        const rect = e.currentTarget.getBoundingClientRect();
        const item = document
          .elementFromPoint(horizontal ? e.clientX : rect.left + 8, horizontal ? rect.top + 8 : e.clientY)
          ?.closest(horizontal ? "[data-tool]" : "[data-row]");
        const to = Number(item?.getAttribute(horizontal ? "data-tool" : "data-row") ?? s.to);
        if (!horizontal) {
          const body = e.currentTarget.closest(".rr-body");
          if (body) {
            const area = body.getBoundingClientRect();
            if (e.clientY < area.top + 30) body.scrollTop -= 12;
            else if (e.clientY > area.bottom - 30) body.scrollTop += 12;
          }
        }
        if (to !== s.to || !drag) setDrag({ from, to });
        s.to = to;
      },
      onPointerUp(e: PointerEvent<HTMLElement>) {
        const s = start.current;
        if (!s || s.id !== e.pointerId) return;
        suppress.current = s.moved;
        cancel();
        if (s.moved && from !== s.to) drop(from, s.to);
      },
      onClickCapture(e: React.MouseEvent) {
        if (e.detail && suppress.current) {
          e.preventDefault();
          e.stopPropagation();
        }
        suppress.current = false;
      },
      onLostPointerCapture: cancel,
      onPointerCancel: cancel,
    };
  }
  return { handle, drag, cancel };
}

// A short click stays a normal command. Horizontal gestures in the toolbar
// still reorder pins. Pulling a button off its row floats it in FlexLayout.
function useLift(a: Arrangement, edit: OpenWorkspace) {
  const start = useRef<{ x: number; y: number; id: number; moving: boolean } | null>(null);
  const suppress = useRef(false);
  return (name: string, reorder: boolean, original?: ReturnType<ReturnType<typeof useReorder>["handle"]>) => {
    function cancel(e: PointerEvent<HTMLElement>) {
      if (start.current?.id !== e.pointerId) return;
      e.currentTarget.style.removeProperty("translate");
      start.current = null;
      original?.onPointerCancel();
    }
    return {
      onPointerDown(e: PointerEvent<HTMLElement>) {
        if (e.button !== 0 || !e.isPrimary || !a.boxes.has(name)) return original?.onPointerDown(e);
        suppress.current = false;
        start.current = { x: e.clientX, y: e.clientY, id: e.pointerId, moving: false };
        e.currentTarget.setPointerCapture(e.pointerId);
        original?.onPointerDown(e);
      },
      onPointerMove(e: PointerEvent<HTMLElement>) {
        const p = start.current;
        if (!p || e.pointerId !== p.id) return original?.onPointerMove(e);
        if (p.moving) {
          e.currentTarget.style.translate =
            (e.clientX - p.x) / a.ratio + "px " + (e.clientY - p.y) / a.ratio + "px";
          return;
        }
        const distance =
          reorder && !a.current[name]
            ? Math.abs(e.clientY - p.y)
            : Math.hypot(e.clientX - p.x, e.clientY - p.y);
        if (distance < 12 || !e.buttons) return original?.onPointerMove(e);
        original?.onPointerCancel();
        suppress.current = true;
        p.moving = true;
        e.currentTarget.style.translate = "0px 0px";
      },
      onPointerUp(e: PointerEvent<HTMLElement>) {
        const p = start.current;
        start.current = null;
        if (p?.moving) {
          e.currentTarget.style.removeProperty("translate");
          edit({ name, x: e.clientX, y: e.clientY });
        } else original?.onPointerUp(e);
      },
      onPointerCancel: cancel,
      onLostPointerCapture: cancel,
      onClickCapture(e: React.MouseEvent) {
        if (suppress.current && e.detail) {
          e.preventDefault();
          e.stopPropagation();
        } else original?.onClickCapture(e);
        suppress.current = false;
      },
    };
  };
}

function Shortcuts({
  bar,
  send,
  move,
  edit,
  a,
}: {
  a: Arrangement;
  edit: OpenWorkspace;
  bar: Ribbon;
  send: Dispatch;
  move: (a: number, b: number) => void;
}) {
  const { handle, drag, cancel } = useReorder(true, move);
  const lift = useLift(a, edit);
  const { x, y, width, height, scale, edit: editX, editWidth, buttons } = bar;
  const style = { top: y, height, zoom: scale };
  const customize = () => send(tools.length);
  return (
    <>
      <nav
        aria-label="Radar shortcuts"
        className="rr-bar"
        style={{ ...style, left: x, width }}
        onKeyDown={(e) => {
          if (e.key === "Escape") cancel();
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          customize();
        }}
      >
        {buttons.flatMap((code, i) => {
          const label = tools[code & 15].label;
          return (a.current[label + copySuffix] ? [false, true] : [false]).map((copy) => {
            const id = code & 15;
            const { icon: Icon, label, hint } = tools[id];
            const on = Boolean(code & 16),
              disabled = Boolean(code & 32);
            const split =
              i && Math.min(2, Math.floor((buttons[i - 1] & 15) / 3)) !== Math.min(2, Math.floor(id / 3));
            const props = {
              ...(copy ? {} : lift(label, true, handle(id))),
              "data-tool": copy ? undefined : id,
              style: copy
                ? {
                    ...a.style(label + copySuffix),
                    position: "absolute" as const,
                    left: (a.boxes.get(label)?.x ?? x) - x,
                    width: (a.boxes.get(label)?.w ?? 90) - 6,
                    top: 4,
                    bottom: 4,
                  }
                : a.style(label),
              title: disabled ? "Close the open panel to use map tools" : hint,
              className: [
                split ? "split" : "",
                drag?.from === id ? "moving" : "",
                drag?.to === id ? "target" : "",
              ].join(" "),
            };
            const content = (
              <>
                <Icon size={18} />
                {label}
                {!!(code & 64) && <i />}
              </>
            );
            return id === 9 ? (
              <a
                {...props}
                key={copy ? label + copySuffix : id}
                href={broadcastLink()}
                target="_blank"
                rel="noopener noreferrer"
                draggable={false}
              >
                {content}
              </a>
            ) : (
              <button
                {...props}
                key={copy ? label + copySuffix : id}
                disabled={disabled}
                aria-pressed={on}
                onClick={() => send(id)}
              >
                {content}
              </button>
            );
          });
        })}
      </nav>
      <div className="rr-bar" style={{ ...style, left: editX, width: editWidth }}>
        <button
          className="split"
          style={a.style("Customize")}
          data-target="Edit top bar"
          title="Customize shortcuts · T"
          aria-haspopup="dialog"
          onClick={customize}
        >
          <SlidersHorizontal size={18} />
          Shortcuts
        </button>
      </div>
    </>
  );
}

function Editor({
  draft,
  close,
  docked,
  canDock,
}: {
  canDock: boolean;
  docked: boolean;
  draft: Draft;
  close: (action?: string, pins?: number[]) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const { pins: original, move } = draft;
  const [history, setHistory] = useState(() =>
    move ? [original, reorder(original, original.indexOf(move[0]), original.indexOf(move[1]))] : [original],
  );
  const [at, jump] = useState(history.length - 1);
  const pins = history[at];
  const dirty = pins.join() !== original.join();
  const commit = (next: number[]) => {
    if (next.join() === pins.join()) return;
    setHistory([...history.slice(Math.max(0, at - 79), at + 1), next]);
    jump(Math.min(80, at + 1));
  };
  const moveRow = (from: number, to: number) => {
    if (to >= 0 && to < pins.length) commit(reorder(pins, from, to));
  };
  const { drag, handle, cancel } = useReorder(false, moveRow);
  useLayoutEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => node.close();
  }, []);
  const undo = () => jump(Math.max(0, at - 1)),
    redo = () => jump(Math.min(history.length - 1, at + 1));
  return (
    <dialog
      className="rr-dialog"
      ref={dialog}
      aria-labelledby="rr-title"
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") {
          e.preventDefault();
          if (drag) cancel();
          else close();
        }
        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "z") {
          e.preventDefault();
          if (e.shiftKey) redo();
          else undo();
        }
      }}
    >
      <header>
        <div>
          <h2 id="rr-title">Customize radar</h2>
          <span>
            {draft.name} · {draft.custom ? "Custom tool set" : "Radar workspace"}
          </span>
        </div>
        <button aria-label="Close without saving" onClick={() => close()}>
          <X />
        </button>
      </header>
      <div className="rr-body">
        <section className="rr-work">
          <h3>Workspace</h3>
          {canDock && !docked && (
            <button disabled={dirty} data-target="Radar templates" onClick={() => close("templates")}>
              <LayoutGrid />
              <span>
                Radar templates<small>Choose a layout and start using it</small>
              </span>
              <ChevronRight />
            </button>
          )}
          {(canDock || docked) && (
            <button disabled={dirty} data-target="Dock panels" onClick={() => close("dock")}>
              <PanelsTopLeft />
              <span>
                {docked ? "Close dock" : "Open saved dock"}
                <small>{docked ? "Return to full radar" : "Resume your last dock or template"}</small>
              </span>
              <ChevronRight />
            </button>
          )}
          {links.map(({ action, label, hint, icon: Icon }) => (
            <button
              key={action}
              data-target={label}
              disabled={dirty || (action === "layout" && !draft.layout)}
              onClick={() => close(action)}
            >
              <Icon />
              <span>
                {label}
                <small>{hint}</small>
              </span>
              <ChevronRight />
            </button>
          ))}
          {draft.layout && draft.layout !== "national" && (
            <div className="rr-parts">
              <h3>Jump to</h3>
              {!docked &&
                draft.layout === "radar" &&
                parts.map(({ label, icon: Icon }) => (
                  <button key={label} disabled={dirty} onClick={() => close(label)}>
                    <Icon />
                    {label}
                  </button>
                ))}
              <button disabled={dirty} onClick={() => close("charts")}>
                <ChartLine />
                Charts
              </button>
            </div>
          )}
          <p role="status">
            {dirty
              ? "Save or cancel your shortcut changes before switching editors."
              : docked
                ? "Choose Edit layout in the top bar to move or resize panels."
                : !draft.layout
                  ? "Choose Edit layout to drag tabs and resize panels."
                  : draft.custom
                    ? "These shortcuts apply when you switch back to the Midnight toolbar."
                    : "Press E to edit the layout. Drag along the toolbar to reorder shortcuts."}
          </p>
        </section>
        <section className="rr-pins">
          <div className="rr-heading">
            <h3>
              Toolbar{" "}
              <span>
                {pins.length} / {tools.length}
              </span>
            </h3>
            <button aria-label="Undo" title="Undo" disabled={!at} onClick={undo}>
              <Undo2 />
            </button>
            <button aria-label="Redo" title="Redo" disabled={at === history.length - 1} onClick={redo}>
              <Redo2 />
            </button>
          </div>
          <p>Drag to reorder. Hidden tools stay in More.</p>
          <ShortcutRows pins={pins} commit={commit} moveRow={moveRow} handle={handle} drag={drag} />
        </section>
      </div>
      <footer>
        <button data-target="Reset pins" onClick={() => commit(defaults)}>
          <RotateCcw />
          Reset shortcuts
        </button>
        <button data-target="Cancel pins" onClick={() => close()}>
          Cancel
        </button>
        <button data-target="Save pins" className="rr-save" onClick={() => close("save", pins)}>
          <Check />
          Save shortcuts
        </button>
      </footer>
    </dialog>
  );
}

function ShortcutRows({
  pins,
  commit,
  moveRow,
  handle,
  drag,
}: {
  pins: number[];
  commit: (next: number[]) => void;
  moveRow: (from: number, to: number) => void;
  handle: ReturnType<typeof useReorder>["handle"];
  drag: ReturnType<typeof useReorder>["drag"];
}) {
  return (
    <div className="rr-list">
      {[...pins, ...defaults.filter((id) => !pins.includes(id))].map((id, i) => {
        const visible = i < pins.length;
        const { label, icon: Icon, name = label } = tools[id];
        return (
          <div
            key={id}
            data-row={visible ? i : undefined}
            className={[
              "rr-row",
              visible ? "" : "hidden",
              drag?.from === i ? "moving" : "",
              drag?.to === i ? "target" : "",
            ].join(" ")}
          >
            <span className="rr-handle" {...(visible ? handle(i) : {})}>
              <GripVertical />
              <Icon />
              {label}
            </span>
            {visible && (
              <>
                <button
                  data-target={"Move " + name + " up"}
                  aria-label={"Move " + label + " up"}
                  disabled={!i}
                  onClick={() => moveRow(i, i - 1)}
                >
                  <ChevronUp />
                </button>
                <button
                  data-target={"Move " + name + " down"}
                  aria-label={"Move " + label + " down"}
                  disabled={i === pins.length - 1}
                  onClick={() => moveRow(i, i + 1)}
                >
                  <ChevronDown />
                </button>
              </>
            )}
            <button
              data-target={"Pin " + name}
              aria-label={(visible ? "Hide " : "Show ") + label}
              title={visible ? "Move to More" : "Show on toolbar"}
              onClick={() => commit(visible ? pins.filter((k) => k !== id) : [...pins, id])}
            >
              {visible ? <Eye /> : <EyeOff />}
            </button>
          </div>
        );
      })}
    </div>
  );
}
function DockShortcuts({ pins, commit }: { pins: number[]; commit: (next: number[]) => void }) {
  const moveRow = (from: number, to: number) => {
    if (to >= 0 && to < pins.length) commit(reorder(pins, from, to));
  };
  const { drag, handle } = useReorder(false, moveRow);
  return (
    <>
      <p>
        {pins.length} of {defaults.length} shown on the radar toolbar. Hidden tools stay in Tools.
      </p>
      <div className="rr-body">
        <div className="rd-pin-preview">
          {pins.map((i) => (
            <span key={i}>{tools[i].label}</span>
          ))}
        </div>
        <ShortcutRows {...{ pins, commit, moveRow, handle, drag }} />
      </div>
      <button onClick={() => commit(defaults)}>Reset shortcuts</button>
    </>
  );
}

export function mount(
  action: Dispatch,
  customize: Customize,
  select: Dispatch,
  repaint: () => void,
  command: RadarDock,
) {
  const host = document.createElement("div");
  host.id = "radar-desktop";
  document.body.append(host);
  const root = createRoot(host, {
    onUncaughtError(error) {
      // Let the canvas resume handling both shortcuts and customization.
      host.remove();
      Reflect.deleteProperty(globalThis, "__radarUI");
      document.getElementById("hookecho")?.focus();
      console.warn("Returning to built-in radar controls", error);
    },
  });
  let last: Ribbon | undefined, next: Ribbon | undefined, draft: Draft | undefined, move: Draft["move"];
  let nav: ViewBar | undefined, offered: ViewBar | undefined;
  const focus = () => document.getElementById("hookecho")?.focus({ preventScroll: true });
  const a = new Arrangement(paint, repaint, focus);
  const store = new ScanStore();
  const national = new NationalStore();
  let dock: typeof import("./dock") | undefined;
  let browsing: "saved" | "customize" | false = false;
  let initialTemplate: string | undefined;
  let fromMap = false;
  let target: WorkspaceTarget | undefined;
  let docked = false;
  let loadingDock = false;
  let canvasPanels: import("./dock").CanvasPanels | undefined;
  let railSlot: HTMLDivElement | null = null;
  function setRailSlot(node: HTMLDivElement | null) {
    if (node === railSlot) return;
    railSlot = node;
    paint();
  }
  let nationalSlot: HTMLDivElement | null = null;
  function setNationalSlot(node: HTMLDivElement | null) {
    if (node === nationalSlot) return;
    nationalSlot = node;
    paint();
  }
  // Keep entry state across temporary unmounts at the desktop breakpoint.
  let compareProfile: string | undefined;
  function enterTemplate(id: string | undefined) {
    if (id !== "compare") {
      compareProfile = undefined;
    } else if (profile !== compareProfile && nav && nav.current >= 0) {
      compareProfile = profile;
      if (nav.current < 2) choose(2);
    }
  }
  let profile = "";
  let catalog: [string, string, string][] = [];
  function requestCatalog() {
    if (!catalog.length) command("catalog", 0);
  }

  const desktop = matchMedia("(min-width: 820px) and (min-height: 400px)");
  let mobileDock = false,
    phoneEntry = false,
    mobileFrame = false;
  // Resizing a window must not remount a draft or replace a desktop tree
  // with a phone tree. Choose the storage scope only when entering the dock.
  let dockProfile = "";
  const scope = () => (desktop.matches ? profile : profile + "::phone");
  const toggleDock = async (browse: typeof browsing = false) => {
    if (!dock) {
      // A second click during the lazy import must not toggle the workspace back off.
      if (loadingDock) return;
      loadingDock = true;
      try {
        dock = await import("./dock");
        canvasPanels = new dock.CanvasPanels(repaint);
      } catch {
        initialTemplate = undefined;
        window.alert("Dock panels could not load. Reconnect and choose Edit layout to try again.");
        return;
      } finally {
        loadingDock = false;
      }
    }
    if (browse) {
      browsing = browse;
      paint();
      return;
    }
    if (!docked) dockProfile = scope();
    docked = !docked;
    mobileDock = docked && !desktop.matches;
    if (!docked) {
      fromMap = false;
      compareProfile = undefined;
      initialTemplate = undefined;
      target = undefined;
      rememberTemplate(dockProfile, false);
    }
    const url = new URL(location.href);
    if (docked) url.searchParams.set("dock", "");
    else url.searchParams.delete("dock");
    history.replaceState(history.state, "", url);
    paint();
    requestAnimationFrame(focus);
    repaint();
  };
  desktop.addEventListener("change", () => {
    if (docked) mobileDock = true;
    initialTemplate = undefined;
    paint();
    repaint();
  });
  const flexActive = () => docked && (desktop.matches || mobileDock);
  let launchDock: boolean | undefined;
  function choose(id: number) {
    focus();
    select(id);
  }

  function send(id: number) {
    focus();
    action(id);
  }
  function editLayout(next?: WorkspaceTarget) {
    if (loadingDock) return;
    if (docked && !flexActive()) {
      mobileDock = true;
      initialTemplate = "flex";
      paint();
      repaint();
      return;
    }
    if (docked) return;
    fromMap = true;
    target = next;
    browsing = false;
    initialTemplate = "flex";
    void toggleDock();
  }
  function close(route?: string, pins: number[] = []) {
    draft = undefined;
    if (!docked && desktop.matches && route && parts.some((p) => p.label === route)) {
      paint();
      editLayout({ name: route === "Color scale" ? "Scale" : route });
      return;
    }
    if (route === "dock" || route === "templates") {
      paint();
      void toggleDock(route === "templates" ? "customize" : false);
      return;
    }
    if (
      docked &&
      (route === "layout" || route === "saved" || route === "charts" || parts.some((p) => p.label === route))
    )
      void toggleDock();
    paint();
    requestAnimationFrame(focus);
    if (route) customize(route, new Uint8Array(pins));
  }
  // egui receives key events on the map canvas. Give the map focus after
  // using a React tab or button, without taking letters from editors.
  const canvas = document.getElementById("hookecho");
  window.addEventListener("keydown", (e) => {
    const pageZoom = e.key === "PageUp" || e.key === "PageDown";
    if (!canvas || !host.isConnected || (!pageZoom && !/^[wasdzx]$/i.test(e.key)) || e.defaultPrevented ||
        e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || e.isComposing) return;
    if (draft || browsing || a.editing || document.querySelector(
      '.rd-workspace[data-mode="edit"], dialog[open], [aria-modal="true"], #he-setup',
    )) {
      if (e.target === canvas) e.stopPropagation();
      return;
    }
    if (e.target === canvas) {
      // egui handles the zoom. Suppress the browser's page scroll on the map only.
      if (pageZoom) e.preventDefault();
      return;
    }
    if (e.repeat || !(e.target instanceof HTMLElement) ||
        e.target.isContentEditable || e.target.closest("input, textarea, select, [role=textbox]")) return;
    // Map controls are portaled to the body, outside both workspace roots.
    if (e.target === document.body || e.target.closest(".rd-workspace, .rd-hud, #radar-desktop")) {
      focus();
      if (document.activeElement === canvas) {
        e.preventDefault();
        canvas.dispatchEvent(new KeyboardEvent("keydown", { key: e.key, code: e.code }));
      }
    }
  }, true);
  // The browser can keep activeElement on the canvas after an Alt+Tab.
  window.addEventListener("blur", () => {
    if (canvas && document.activeElement === canvas) canvas.blur();
  });
  window.addEventListener("hookecho-theme", paint);
  function paint() {
    // On split tablet headers, reserve the end of the views row for the
    // two 40px targets and their gap. Stay inside the reported bounds so
    // pinned readings, Fold and the shortcut row remain accessible.
    const tablet = phoneEntry && nav && nav.y > 0 && nav.height * nav.scale >= 40 ? nav : undefined;
    const viewBar = tablet ? { ...tablet, width: tablet.width - 90 / tablet.scale } : nav;
    const tabletActions = tablet ? {
      left: (tablet.x + tablet.width) * tablet.scale - 84,
      top: (tablet.y + tablet.height / 2) * tablet.scale - 20,
      right: "auto",
    } : undefined;
    const Workspace = dock?.RadarWorkspace;
    const Picker = dock?.TemplatePicker;
    root.render(
      <>
        <style>{css}</style>
        <ThemePicker command={command} />
        {!draft && !browsing && (
          <National
            arrange={flexActive() ? undefined : a}
            store={national}
            command={command}
            slot={nationalSlot}
            railSlot={railSlot}
          />
        )}
        {browsing &&
          Picker &&
          createPortal(
            <Picker
              onFlex={() => editLayout()}
              onClose={() => {
                const from = browsing;
                browsing = false;
                paint();
                if (from === "customize") send(tools.length);
                else {
                  focus();
                  customize("saved", new Uint8Array());
                }
              }}
              onPick={(item) => {
                browsing = false;
                initialTemplate = item?.id ?? "";
                void toggleDock();
              }}
            />,
            document.body,
          )}
        {phoneEntry && !flexActive() && !draft && !browsing && (
          <div className="rr-phone-edit" style={tabletActions}>
            <Voice command={command} floating />
            <button className="rr-start compact" aria-label="Edit layout" title="Edit layout" onClick={() => editLayout()}>
              <PencilRuler size={16} />
            </button>
          </div>
        )}
        {flexActive() && Workspace && (
          <Workspace
            key={dockProfile}
            nationalSlot={setNationalSlot}
            railSlot={setRailSlot}
            nationalView={nav?.current === 1}
            profile={dockProfile}
            fromMap={fromMap}
            catalog={catalog}
            requestCatalog={requestCatalog}
            shortcuts={(pins, commit) => <DockShortcuts pins={pins} commit={commit} />}
            savePins={(pins) => customize("save", new Uint8Array(pins))}
            route={(key) => close(key)}
            single={nav?.current === 0}
            initialTemplate={initialTemplate}
            canvasPanels={canvasPanels!}
            takeTarget={() => {
              const request = target;
              target = undefined;
              return request;
            }}
            close={() => void toggleDock()}
            customize={() => send(tools.length)}
            command={(key, value) => {
              if (key !== "seek" && !key.startsWith("voice:")) focus();
              command(key, value);
            }}
            store={store}
            radar={() => choose(0)}
            viewReady={!!nav && nav.current >= 0}
            enterTemplate={enterTemplate}
            views={views.slice(0, nav?.count ?? 4).map(({ label, icon: Icon, hint }, i) => [
              label,
              <button
                key={label}
                title={hint}
                aria-pressed={nav?.current === i}
                disabled={!nav}
                onClick={() => choose(i)}
              >
                <Icon />
                {label}
              </button>,
            ])}
            tools={Array.from(new Set([...(last?.buttons ?? []).map((code) => code & 15), ...defaults])).map(
              (id) => {
                const { label, icon: Icon, hint } = tools[id];
                const code = last?.buttons.find((value) => (value & 15) === id);
                if (id === 9)
                  return [
                    label,
                    <a key={id} href={broadcastLink()} target="_blank" rel="noopener noreferrer">
                      <Icon />
                      {label}
                    </a>,
                  ];
                return [
                  label,
                  <button
                    key={id}
                    title={hint}
                    disabled={!nav || (id === 1 && nav.current === 1) || !!((code ?? 0) & 32)}
                    aria-pressed={code === undefined ? undefined : !!(code & 16)}
                    onClick={() => send(id)}
                  >
                    <Icon />
                    {label}
                  </button>,
                ];
              },
            )}
          />
        )}

        {!flexActive() && viewBar && <Navigation bar={viewBar} a={a} select={choose} edit={editLayout} />}
        {!flexActive() && last && (
          <Shortcuts
            bar={last}
            edit={editLayout}
            a={a}
            send={send}
            move={(a, b) => {
              move = [a, b];
              send(tools.length);
            }}
          />
        )}
        {draft && (
          <Editor docked={docked} canDock={a.boxes.size > 0 && desktop.matches} draft={draft} close={close} />
        )}
        {!flexActive() && !phoneEntry && !draft && (
          <ArrangeOverlay
            a={a}
            voice={!!nav && <Voice command={command} floating />}
            flex={desktop.matches ? editLayout : undefined}
            shortcuts={(last?.buttons ?? []).map((code) => tools[code & 15].label)}
          />
        )}
      </>,
    );
  }
  return {
    // Reopening setup can change the template after the first frame.
    restartLayout() {
      if (docked) void toggleDock();
      launchDock = undefined;
    },
    canBrowseTemplates: () => desktop.matches && !docked,
    browseTemplates: () => void toggleDock("saved"),
    wantsScan: flexActive,
    viewport: () => (flexActive() ? canvasPanels?.viewport : undefined),
    national: national.update,
    scan: store.scan,
    catalog(json: string) {
      catalog = JSON.parse(json);
      paint();
    },
    frame(name: string, width: number, height: number, ratio: number) {
      if (flexActive() && canvasPanels) {
        canvasPanels.begin(ratio);
        return true;
      }
      mobileFrame = true;
      if (profile !== name) initialTemplate = undefined;
      profile = name;
      if (launchDock === undefined) {
        const requested = new URLSearchParams(location.search).get("dock");
        initialTemplate = requested || undefined;
        launchDock = requested !== null || opensTemplate(scope());
      }
      if (launchDock && !docked) {
        launchDock = false;
        void toggleDock();
      }
      if (!desktop.matches) return false;
      return a.frame(name, width, height, ratio);
    },
    place(name: string, x: number, y: number, w: number, h: number) {
      return flexActive() ? canvasPanels?.place(name, w, h, x) : a.place(name, x, y, w, h);
    },
    views(
      x: number,
      y: number,
      width: number,
      height: number,
      scale: number,
      count: number,
      current: number,
    ) {
      offered = { x, y, width, height, scale, count, current };
    },
    begin(
      x: number,
      y: number,
      width: number,
      height: number,
      edit: number,
      editWidth: number,
      scale: number,
    ) {
      next = { x, y, width, height, edit, editWidth, scale, buttons: [] };
    },
    tool(id: number, on: boolean, enabled: boolean, badge: boolean) {
      if (id >= tools.length) {
        next = undefined;
        return;
      }
      next?.buttons.push(id | (on ? 16 : 0) | (enabled ? 0 : 32) | (badge ? 64 : 0));
    },
    finish(visible: boolean, blocked: boolean) {
      const bar = visible && !blocked ? next : undefined;
      const view = blocked ? undefined : offered;
      const layoutChanged = flexActive() ? canvasPanels?.finish() : a.finish(!!view);
      next = undefined;
      offered = undefined;
      const showPhone = mobileFrame && !blocked && (!desktop.matches || (!view && !bar));
      mobileFrame = false;
      const sameView =
        phoneEntry === showPhone &&
        !layoutChanged &&
        ((!nav && !view) ||
          (nav &&
            view &&
            nav.current === view.current &&
            nav.count === view.count &&
            nav.x === view.x &&
            nav.y === view.y &&
            nav.scale === view.scale &&
            nav.width === view.width &&
            nav.height === view.height));
      phoneEntry = showPhone;
      nav = view;
      // Ignore radar repaints, including every frame of a playback loop.
      if (sameView && !bar && !last) return;
      if (
        sameView &&
        bar &&
        last &&
        bar.x === last.x &&
        bar.y === last.y &&
        bar.width === last.width &&
        bar.height === last.height &&
        bar.edit === last.edit &&
        bar.editWidth === last.editWidth &&
        bar.scale === last.scale &&
        bar.buttons.length === last.buttons.length &&
        bar.buttons.every((code, i) => code === last!.buttons[i])
      )
        return;
      last = bar;
      paint();
    },
    open(pins: number[], layout: string, name: string, custom: boolean) {
      if (draft) return true;
      if (
        typeof HTMLDialogElement === "undefined" ||
        !HTMLDialogElement.prototype.showModal ||
        pins.some((id) => !tools[id])
      )
        return false;
      draft = { pins, layout, name, custom, move: move?.every((id) => pins.includes(id)) ? move : undefined };
      move = undefined;
      paint();
      return true;
    },
  };
}
