import {
  createContext,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { Voice } from "./voice";
import {
  Actions,
  Layout,
  Model,
  useUndo,
  DockLocation,
  TabNode,
  TabSetNode,
  type IJsonRowNode,
  type IJsonTabSetNode,
  type IJsonModel,
  type ILayoutApi,
} from "flexlayout-react";
import {
  Search,
  Pin,
  Pencil,
  PanelsTopLeft,
  SwatchBook,
  Volume2,
  BookOpen,
  Scan,
  Radio,
  RadioTower,
  History,
  TriangleAlert,
  MapPin,
  Plus,
  Minus,
  LocateFixed,
  Check,
  ArrowUp,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  Layers,
  ChevronRight,
  PanelRight,
  PanelLeft,
  Maximize2,
  Minimize2,
  Undo2,
  Redo2,
  RotateCcw,
  X,
  Play,
  Pause,
  SkipBack,
  SkipForward,
  GripVertical,
  ChevronDown,
} from "lucide-react";
import { editKey } from "./arrange";
import { opensTemplate, rememberTemplate } from "./dock-preference";
import type { ScanStore } from "./radar";
import { touchDock } from "../../broadcast/ui/touch-dock";
import dark from "flexlayout-react/style/dark.css";
import styles from "./dock.css";
import { ThemeButton } from "./themes";
import {
  features,
  panels,
  findTemplate,
  LayoutMap,
  TemplatePicker,
  type Panel,
  type Template,
  type Tile,
} from "./templates";
import { useCanvasTabs, persistentModel, CanvasPanels, CameraGrip, cameraConfig } from "./canvas-panel";
export { TemplatePicker, CanvasPanels };

const products = {
  REF: "Reflectivity",
  VEL: "Velocity",
  SRV: "Storm relative",
  CC: "Correlation",
  ZDR: "Differential reflectivity",
  SW: "Spectrum width",
  PHI: "Differential phase",
  KDP: "Specific differential phase",
};
type Command =
  | `voice:${string}`
  | "theme"
  | `national:${string}`
  | keyof typeof products
  | `speak:${string}`
  | `frame:${string}`
  | "catalog"
  | "opacity"
  | "overlay"
  | `tool:${string}`
  | `place:${string}`
  | `alert:${string}`
  | "toggle"
  | "previous"
  | "next"
  | "restart"
  | "seek"
  | "site"
  | "detail"
  | "filter"
  | "speed"
  | "live"
  | "replay"
  | "warnings"
  | "locate"
  | "flat"
  | "3d"
  | "pin"
  | "clearPin"
  | "zoomIn"
  | "zoomOut";
export type RadarDock = (command: Command, value: number) => void;
// An individual control can leave its group and occupy its own FlexLayout tab.
// Its original group owns it again as soon as that tab closes.
const controls = {
  Views: ["Radar", "National", "Dual", "Quad", "Wipe", "2D", "3D", "Zoom in", "Zoom out", "Pin", "Locate"],
  Station: ["Site", "Warnings", "Live", "Replay", "Source", "Tilt", "Filter"],
  Products: Object.keys(products),
  Tools: [
    "Layers",
    "MRMS",
    "SPC",
    "Places",
    "Map & colors",
    "Forecast",
    "Settings",
    "Map tools",
    "Field mode",
    "Broadcast",
  ],
  Playback: ["Previous", "Loop", "Next", "Restart", "Timeline", "Speed"],
};
// A separate working layout keeps experiments out of Midnight and the ten presets.
const small = () => innerWidth < 820 || innerHeight < 400;
const flexDesk = { id: "flex", name: "My workspace" } as const;
type Workspace = Template | typeof flexDesk;
const workspace = (id: string | null) => (id === flexDesk.id ? flexDesk : findTemplate(id));
const names = new Set<string>([...Object.values(controls).flat(), ...features]);
const extended = new Set<string>([...features, "Places", "Layers", "Pin", "Forecast", "Warnings"]);
function tab(name: string) {
  return {
    type: "tab" as const,
    id: "dock-" + name,
    name,
    component: name,
    enableDrag: true,
    enablePin: name !== "Map",
    enableClose: name !== "Map",
  };
}
let splitId = 0;
const global: IJsonModel["global"] = {
  tabEnableClose: false,
  tabEnableRename: false,
  tabEnablePopout: false,
  tabEnableFloat: false,
  tabSetEnableCloseButton: false,
  tabSetEnableMaximize: true,
  tabEnablePin: true,
  tabSetEnableTabGroups: false,
  tabSetMinWidth: 134,
  tabSetMinHeight: 52,
  tabSetEnableTabScrollbar: true,
};
function limits(panel: string, id: string) {
  if (small()) return { minHeight: 82, minWidth: 135 };
  if (id === "station" && ["Station", "Products", "Scale"].includes(panel))
    return {
      minWidth: 244,
      minHeight: ({ Station: 216, Products: 230, Scale: 111 } as Record<string, number>)[panel],
    };
  if (id === "wide" && ["Station", "Products"].includes(panel))
    return { minWidth: 227, minHeight: panel === "Station" ? 211 : 228 };
  if (id === "watch" && panel === "Bulletin") return { minWidth: 248, minHeight: 170 };
  if (id === "field")
    return { minWidth: 218, minHeight: panel === "Places" ? 185 : panel === "Playback" ? 148 : 172 };
  if (id === "layers" && ["Layers", "Scale"].includes(panel))
    return { minWidth: 250, minHeight: panel === "Layers" ? 238 : 135 };
  if (id === "volume" && ["Structure", "Products"].includes(panel))
    return { minWidth: 260, minHeight: panel === "Structure" ? 244 : 221 };
  if (id === "forecast")
    return { minWidth: panel === "Pin" ? 184 : panel === "Playback" ? 248 : 225, minHeight: 162 };
  return {
    minHeight: panel === "History" ? 139 : panel === "Products" ? 95 : panel === "Warnings" ? 102 : 100,
  };
}
function group(names: string[], weight: number, selected = 0, template?: Workspace): IJsonTabSetNode {
  const map = names.includes("Map");
  return {
    type: "tabset",
    weight,
    selected,
    ...(template && !map ? limits(names[0], template.id) : {}),
    ...(map
      ? {
          enableClose: false,
          enableDrag: true,
          enableDrop: false,
          enableTabStrip: true,
          minWidth: small() ? 140 : template ? 265 : 610,
          minHeight: small() ? 130 : template ? 210 : 400,
        }
      : {}),
    children: names.map(tab),
  };
}
// Empty drawer rails take no map space. A tab on a rail toggles its panel.
function drawers(flex = false): NonNullable<IJsonModel["borders"]> {
  return (["left", "right", "bottom"] as const).map((location) => ({
    type: "border",
    location,
    enableAutoHide: true,
    size: location === "bottom" ? 110 : 280,
    selected: -1,
    children: flex
      ? { left: ["Layers", "Places"], right: ["Warnings"], bottom: ["Scale", "Forecast"] }[location].map(tab)
      : [],
  }));
}
function preset(left = false, compact = false, id?: string) {
  const children = [
    compact
      ? group(["Map"], 74)
      : {
          type: "row",
          weight: 74,
          children: [
            group(["Views"], 11),
            group(["Map"], 78, 0, workspace(id ?? null)),
            group(["Playback"], 11),
          ],
        },
    {
      type: "row",
      weight: 26,
      children: compact
        ? [group(["Station", "Views", "Tools"], 50), group(["Products", "Playback", "Scale"], 50)]
        : [group(["Station"], 24), group(["Products"], 30), group(["Scale"], 14), group(["Tools"], 32)],
    },
  ];
  return Model.fromJson({
    global,
    borders: drawers(),
    layout: { type: "row", id, children: left ? children.reverse() : children },
  });
}

// Keep the template identity in the root so FlexLayout undo/redo restores
// the matching storage slot as well as the splits.
function factory(template?: Workspace) {
  if (small() && (!template || template === flexDesk)) {
    const children = [
      group(["Map"], 70, 0, template),
      group(["Playback", "Station", "Products", "Views", "Tools", "Scale"], 30),
    ];
    return Model.fromJson({
      global,
      borders: drawers(),
      layout: {
        type: "row",
        id: template?.id,
        children: innerHeight >= innerWidth ? [{ type: "row", children }] : children,
      },
    });
  }
  if (!template) return preset();
  if (!("tiles" in template)) {
    return Model.fromJson({
      global,
      borders: drawers(true),
      layout: {
        type: "row",
        id: template.id,
        children: [
          {
            type: "row",
            weight: 77,
            children: [
              group(["Views"], 9),
              group(["Map"], 81, 0, template),
              { ...group(["Playback"], 10), minHeight: 87 },
            ],
          },
          {
            type: "row",
            weight: 23,
            children: [group(["Station"], 28), group(["Products"], 34), group(["Tools"], 38)],
          },
        ],
      },
    });
  }
  if (small()) {
    const names: string[] = [];
    const collect = (tile: Tile): void => {
      if ("tabs" in tile) names.push(...tile.tabs.filter((n) => n !== "Map"));
      else tile.split.forEach(collect);
    };
    template.tiles.forEach(collect);
    return compactDesk(template.id, names);
  }
  const build = (tile: Tile): IJsonRowNode | IJsonTabSetNode =>
    "tabs" in tile
      ? group(tile.tabs, tile.weight, 0, template)
      : { type: "row", weight: tile.weight, children: tile.split.map(build) };
  return Model.fromJson({
    global,
    borders: drawers(),
    layout: { type: "row", id: template.id, children: template.tiles.map(build) },
  });
}
const activeKey = (profile: string) => "hookecho-dock-active-v1:" + profile;
const storageKey = (profile: string, template?: Workspace) =>
  template ? "hookecho-template-v1:" + template.id + ":" + profile : "hookecho-dock-v1:" + profile;

// Keep unsaved edits across switches and dock remounts in this tab. Prefer
// persistent storage again as soon as the same key can be saved.
const unsaved = new Map<string, string>();
function readLayout(key: string) {
  return unsaved.get(key) ?? localStorage.getItem(key);
}
function writeLayout(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
    unsaved.delete(key);
    return true;
  } catch {
    unsaved.set(key, value);
    return false;
  }
}

function lastTemplate(profile: string) {
  try {
    return workspace(readLayout(activeKey(profile)));
  } catch {
    return undefined;
  }
}

function compactDesk(id: string | undefined, names: string[]) {
  // This read-only fallback can be created on desktop before the user
  // narrows the window. Keep its map and HUD inside the phone viewport.
  const map = { ...group(["Map"], 68), minWidth: 140, minHeight: 130 };
  const children = [map, ...(names.length ? [group(names, 32)] : [])];
  return Model.fromJson({
    global,
    borders: drawers(),
    layout: { type: "row", id, children: innerHeight >= innerWidth ? [{ type: "row", children }] : children },
  });
}

// Exact old factory signatures only. Preserve customized splits, pinned tabs,
// floats and drawers, including earlier Compare arrangements.
const legacy: Record<string, string[]> = {
  focus: [
    "100(96(Map),4(Playback,Products,Station,Scale,Views,Tools))",
    "100(86(Map),14(Playback,Products,Station,Scale,Views,Tools))",
  ],
  station: [
    "17(28(Station),44(Products,Tools),11(Scale),17(Playback,Views)),83(Map)",
    "25(31(Station),43(Products,Tools),13(Scale),13(Playback,Views)),75(Map)",
  ],
  watch: [
    "100(4(21(Warnings),54(Views,Tools),25(Scale)),92(Map),4(Playback,Station,Products))",
    "100(16(26(Warnings),49(Views,Tools),25(Scale)),84(Map),14(Playback,Station,Products))",
  ],
  compare: [
    "100(4(Views,Station,Products,Tools,Scale),92(Map),3(Playback))",
    "100(8(Views,Station,Products,Tools,Scale),86(Map),6(Playback))",
    "17(56(Views,Tools),44(Station)),62(Map),21(50(Products),18(Scale),32(Playback))",
  ],
  replay: [
    "100(92(Map),3(Playback),5(68(Products,Station),32(Scale,Views,Tools)))",
    "100(72(Map),12(Playback),16(68(Products,Station),32(Scale,Views,Tools)))",
  ],
  field: [
    "85(Map),15(5(Locate),5(Places),40(Views,Playback,Scale),50(Tools,Station,Products))",
    "76(Map),24(15(Locate),15(Places),37(Views,Playback,Scale),33(Tools,Station,Products))",
  ],
  layers: [
    "84(96(Map),4(Scale,Playback)),16(6(Layers),56(Tools,Views),38(Products,Station))",
    "78(85(Map),15(Scale,Playback)),22(16(Layers),49(Tools,Views),35(Products,Station))",
  ],
  volume: [
    "17(6(50(3D),50(Tilt)),49(Products),45(Station,Tools)),83(4(Views),92(Map),4(Scale,Playback))",
    "24(15(50(3D),50(Tilt)),45(Products),40(Station,Tools)),76(13(Views),87(Map),14(Scale,Playback))",
  ],
  forecast: [
    "100(4(Views,Tools),92(Map),4(13(Pin),74(Playback,Station,Products,Scale),13(Forecast)))",
    "100(14(Views,Tools),70(Map),16(21(Pin),56(Playback,Station,Products,Scale),23(Forecast)))",
  ],
  wide: [
    "100(3(Playback),97(84(Map),16(33(Station),55(Products,Views,Tools),12(Scale))))",
    "100(13(Playback),87(75(Map),25(34(Station),39(Products,Views,Tools),27(Scale))))",
  ],
};
function oldFactory(layout: IJsonRowNode, template: Template) {
  let pinned = false;
  function signature(node: IJsonRowNode | IJsonTabSetNode): string {
    const children =
      node.type === "row"
        ? (node as IJsonRowNode).children!.map(signature)
        : (node as IJsonTabSetNode).children!.map((t) => {
            if ("pinned" in t && t.pinned) pinned = true;
            return t.name;
          });
    return node.weight + "(" + children.join(",") + ")";
  }
  const shape = layout.children!.map(signature).join(",");
  return !pinned && legacy[template.id]?.includes(shape);
}

// Rebuild the local tree with known tab definitions. Never restore user-supplied
// HTML, URLs, model options or a layout where another tab can hide the map.
function restore(profile: string, template?: Workspace) {
  try {
    const raw = readLayout(storageKey(profile, template));
    if (!raw || raw.length > 48000) return factory(template);
    const remaining = new Set<Panel>(panels);
    const available = new Set(names);
    function acceptTab(tab: NonNullable<IJsonTabSetNode["children"]>[number]) {
      const name = ("component" in tab ? tab.component : undefined) as Panel;
      if (!remaining.delete(name) && !available.delete(name)) throw Error();
      return name;
    }
    function row(node: IJsonRowNode, depth: number): IJsonRowNode {
      if (
        node.type !== "row" ||
        depth > 32 ||
        !node.children?.length ||
        node.children.length > panels.length + names.size
      )
        throw Error();
      return {
        type: "row",
        children: node.children.map((child) => {
          const weight = child.weight ?? 100;
          if (!Number.isFinite(weight) || weight <= 0) throw Error();
          if (child.type === "row") return { ...row(child as IJsonRowNode, depth + 1), weight };
          const set = child as IJsonTabSetNode;
          if (set.type !== "tabset" || !set.children?.length) throw Error();
          const tabs = set.children.map(acceptTab);
          const selected = set.selected ?? 0;
          if (!Number.isInteger(selected) || !tabs[selected] || (tabs.includes("Map") && tabs.length !== 1))
            throw Error();
          const result = group(tabs, weight, selected, template);
          result.children!.forEach((child, index) => {
            const original = set.children![index];
            if (tabs[index] === "Map" && "config" in original)
              Object.assign(child, { config: cameraConfig(original.config) });
            if ("pinned" in original && original.pinned === true && tabs[index] !== "Map")
              Object.assign(child, { pinned: true });
          });
          return result;
        }),
      };
    }
    const stored = JSON.parse(raw) as IJsonRowNode &
      Pick<IJsonModel, "subLayouts" | "borders"> & { closed?: string[] };
    const layout = row(stored, 0);
    if (remaining.has("Map")) throw Error();
    const borders = drawers();
    for (const border of borders) {
      const saved = stored.borders?.find((b) => b.location === border.location);
      if (!saved?.children?.length) continue;
      border.children = saved.children.map((t) => tab(acceptTab(t)));
      if (saved.size && Number.isFinite(saved.size))
        border.size = Math.max(
          border.location === "bottom" ? 70 : 136,
          Math.min((border.location === "bottom" ? innerHeight : innerWidth) * 0.45, saved.size),
        );
      border.selected = -1;
    }
    const subLayouts: NonNullable<IJsonModel["subLayouts"]> = {};
    for (const [key, value] of Object.entries(stored.subLayouts ?? {})) {
      if (!/^[a-f0-9-]{36}$/i.test(key) || value.type !== "float" || !value.rect) throw Error();
      const { x, y, width, height } = value.rect;
      if (![x, y, width, height].every(Number.isFinite)) throw Error();
      const w = Math.min(innerWidth, Math.max(150, width)),
        h = Math.min(innerHeight - 46, Math.max(104, height));
      subLayouts[key] = {
        type: "float",
        layout: row(value.layout, 0),
        rect: {
          x: Math.max(0, Math.min(innerWidth - w, x)),
          y: Math.max(0, Math.min(innerHeight - 46 - h, y)),
          width: w,
          height: h,
        },
      };
    }
    if (
      template &&
      "tiles" in template &&
      !Object.keys(subLayouts).length &&
      !borders.some((b) => b.children?.length) &&
      oldFactory(layout, template)
    ) {
      const upgraded = factory(template);
      const carrySelection = (row: IJsonRowNode) => {
        for (const child of row.children ?? []) {
          if (child.type === "row") carrySelection(child as IJsonRowNode);
          else {
            const set = child as IJsonTabSetNode;
            if (!set.selected) continue;
            const id = set.children?.[set.selected]?.id;
            if (id && upgraded.getNodeById(id)) upgraded.doAction(Actions.selectTab(id));
          }
        }
      };
      carrySelection(layout);
      return upgraded;
    }
    if (template) layout.id = template.id;
    // Only an explicit close may remove a standard panel from the saved tree.
    for (const name of stored.closed ?? []) if (!remaining.delete(name as Panel)) throw Error();
    if (!stored.closed && remaining.size === 2 && remaining.has("Station") && remaining.has("Scale")) {
      // Keep split positions from the five-panel editor.
      const model = Model.fromJson({ global, layout, borders, subLayouts });
      const parent = model.getNodeById("dock-Products")!.getParent()!;
      for (const name of remaining)
        model.doAction(Actions.addTab(tab(name), parent.getId(), DockLocation.CENTER, -1, false));
      return model;
    }
    if (!remaining.size) return Model.fromJson({ global, layout, borders, subLayouts });
  } catch {
    /* Incomplete data or blocked storage. Start with a usable map. */
  }
  return factory(template);
}

// Measure the protected Map tab. Keep the original WebGPU canvas and the
// React controls in their original DOM trees, with a common local origin.
function MapSlot({ panels }: { panels: CanvasPanels }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const slot = ref.current!;
    const canvas = document.getElementById("hookecho")!;
    const controls = document.getElementById("radar-desktop")!;
    const viewport = slot.closest(".rd-layout")!;
    const position = () => panels.measure(slot, viewport, canvas, controls);
    const observer = new ResizeObserver(position);
    observer.observe(slot);
    viewport.addEventListener("scroll", position, true);
    // Tab moves can change origins without changing either rectangle's size.
    const changes = new MutationObserver((records) => {
      if (
        records.some(
          (r) =>
            (r.target as Element).matches?.(
              ".rd-region, .flexlayout__tab, .flexlayout__layout, .flexlayout__tab_moveable",
            ) ||
            [...r.addedNodes, ...r.removedNodes].some(
              (n) => n instanceof Element && (n.matches(".rd-region") || n.querySelector(".rd-region")),
            ),
        )
      )
        position();
    });
    changes.observe(viewport, {
      attributes: true,
      attributeFilter: ["style", "data-panel"],
      subtree: true,
      childList: true,
    });
    document.body.classList.add("rr-docked");
    position();
    return () => {
      observer.disconnect();
      viewport.removeEventListener("scroll", position, true);
      changes.disconnect();
      panels.reset();
      document.body.classList.remove("rr-docked", "rr-dragging-tab");
      document.body.style.removeProperty("--rd-map-left");
      document.body.style.removeProperty("--rd-map-top");
      document.body.style.removeProperty("--rd-map-width");
      document.body.style.removeProperty("--rd-map-height");
      for (const el of [canvas, controls])
        for (const attr of ["left", "top", "width", "height", "clip-path"]) el.style.removeProperty(attr);
    };
  }, []);
  return <div className="rd-map" ref={ref} />;
}

type Buttons = [string, ReactNode][];
export type WorkspaceTarget = { name: string; x?: number; y?: number };
type DockProps = {
  fromMap: boolean;
  single: boolean;
  catalog: [string, string, string][];
  requestCatalog: () => void;
  route: (key: string) => void;
  shortcuts: (pins: number[], commit: (pins: number[]) => void) => ReactNode;
  savePins: (pins: number[]) => void;
  canvasPanels: CanvasPanels;
  takeTarget: () => WorkspaceTarget | undefined;
  railSlot: (node: HTMLDivElement | null) => void;
  nationalSlot: (node: HTMLDivElement | null) => void;
  nationalView: boolean;
  profile: string;
  initialTemplate?: string;
  close: () => void;
  customize: () => void;
  command: RadarDock;
  store: ScanStore;
  views: Buttons;
  tools: Buttons;
  radar: () => void;
  viewReady: boolean;
  enterTemplate: (id?: string) => void;
};

function Scale({ store, command }: Pick<DockProps, "store" | "command">) {
  const { product, details } = useSyncExternalStore(store.subscribe, store.read);
  const legend = details?.legend;
  const colors = legend?.[3];
  const ref = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ctx || !colors) return;
    for (let i = 0; i < 256; i++) {
      ctx.clearRect(i, 0, 1, 1);
      ctx.fillStyle = "#" + colors.slice(i * 8, i * 8 + 8);
      ctx.fillRect(i, 0, 1, 1);
    }
  }, [colors]);
  if (!legend) return <div className="rd-content rd-empty">No station scale in this view</div>;
  const [lo, hi, units] = legend;
  return (
    <div className="rd-content">
      <button
        className="rd-scale"
        title="Edit product colors and filter"
        onClick={() => command("filter", 0)}
      >
        <strong>
          {product} · {units || "Ratio"}
        </strong>
        <canvas ref={ref} width={256} height={1} />
        <span>
          {[0, 1, 2, 3, 4].map((i) => (
            <span key={i}>{Number((lo + ((hi - lo) * i) / 4).toFixed(2))}</span>
          ))}
        </span>
      </button>
    </div>
  );
}

// The last archive scan stays on screen until the live feed responds.
function scanAge(age = "") {
  const match = /^(\d+) min ago$/.exec(age);
  if (!match || Number(match[1]) < 1440) return age;
  const days = Math.floor(Number(match[1]) / 1440);
  return days === 1 ? "1 day ago" : days.toLocaleString() + " days ago";
}

const flatHint = "Face north in 2D · Right-drag left or right to rotate the map";

// FlexLayout retains inactive tabs offscreen. They must obey the same edit
// state as the visible tab when a closed drawer is reopened.
const Editing = createContext(false);
function PanelBody({
  name,
  store,
  command,
  tools,
  views,
  radar,
  model,
  layout,
  stacked,
}: Pick<DockProps, "store" | "command" | "tools" | "views" | "radar"> & {
  name: string;
  model: Model;
  layout: React.RefObject<ILayoutApi | null>;
  stacked: boolean;
}) {
  const {
    site,
    product,
    time,
    playing,
    index,
    count,
    details: d,
  } = useSyncExternalStore(store.subscribe, store.read);
  const editing = useContext(Editing);
  const individual = names.has(name) && name !== "History";
  const group =
    (individual
      ? Object.keys(controls).find((k) => controls[k as keyof typeof controls].includes(name))
      : name === "History"
        ? "Playback"
        : name) ?? name;
  if (!d) return null;
  if (!site && (group === "Products" || group === "Playback"))
    return (
      <div className="rd-content">
        <button onClick={radar}>Switch to station radar</button>
      </div>
    );
  const send = (action: Command) => () => command(action, 0);
  const content = (key: string) => {
    const active = key === product;
    if (group === "Tools" || group === "Views" || name === "Compare") {
      const node = (group === "Tools" ? tools : views).find(([id]) => id === key);
      if (node) return node[1];
    }
    if (group === "Products")
      return (
        <button
          data-product={key}
          title={products[key as keyof typeof products]}
          aria-pressed={active}
          onClick={send(key as Command)}
        >
          <b>{key}</b>
          <span>{products[key as keyof typeof products]}</span>
        </button>
      );
    switch (key) {
      case "Site":
        return (
          <button title="Choose radar station" disabled={!site} onClick={send("site")}>
            <RadioTower />
            <b>{site || "National"}</b>
            <ChevronDown />
            {d.city && <small>{d.city}</small>}
          </button>
        );
      case "Live": {
        const latest = d.live && !playing && index + 1 >= count;
        const live = latest && d.status.startsWith("LIVE");
        const delayed = latest && d.status === "Delayed";
        return (
          <button
            className={delayed ? "rd-live rd-live-delayed" : "rd-live"}
            title={delayed ? "Waiting for a fresh scan. Retry live radar" : "Follow the latest radar scan"}
            aria-pressed={live}
            onClick={send("live")}
          >
            <Radio aria-hidden="true" />
            {live ? "Live" : delayed ? "Delayed" : d.live ? "Latest" : "Go live"}
          </button>
        );
      }
      case "Replay":
        return (
          <button aria-pressed={d.replayOpen} title="Choose a date or past storm" onClick={send("replay")}>
            <History />
            Replay
          </button>
        );
      case "Warnings":
        return <Alerts store={store} command={command} detailed />;
      case "Source":
      case "Tilt":
      case "Filter":
        return (
          <button title={key} disabled={!site} onClick={send(key === "Filter" ? "filter" : "detail")}>
            <small>{key}</small>
            {key === "Source" ? d.source : key === "Tilt" ? d.tilt : d.filter}
          </button>
        );
      case "2D":
      case "3D":
        return (
          <button
            title={key === "2D" ? flatHint : undefined}
            aria-pressed={key === "3D" ? d.raised : !d.raised}
            onClick={send(key === "3D" ? "3d" : "flat")}
          >
            {key}
          </button>
        );
      case "Zoom in":
        return (
          <button title={key} aria-keyshortcuts="Z PageUp" onClick={send("zoomIn")}>
            <Plus />
          </button>
        );
      case "Zoom out":
        return (
          <button title={key} aria-keyshortcuts="X PageDown" onClick={send("zoomOut")}>
            <Minus />
          </button>
        );
      case "Pin":
        return (
          <button title="Pin a reading" aria-pressed={d.picking} onClick={send("pin")}>
            <MapPin />
            {individual ? "Pin" : <span className="rd-pin-label">Pin a reading</span>}
          </button>
        );
      case "Locate":
        return (
          <button title="Locate with GPS" disabled={d.locating} onClick={send("locate")}>
            <LocateFixed />
            {individual && "Locate"}
          </button>
        );
      case "Previous":
      case "Next":
      case "Restart":
        return (
          <button
            title={key === "Restart" ? "Restart loop" : key + " scan"}
            disabled={!count}
            onClick={send(key === "Restart" ? "restart" : key === "Next" ? "next" : "previous")}
          >
            {key === "Restart" ? <RotateCcw /> : key === "Next" ? <SkipForward /> : <SkipBack />}
          </button>
        );
      case "Loop":
        return (
          <button
            className={playing ? "pause" : "play"}
            title={playing ? "Pause loop" : "Play loop"}
            disabled={!count && !playing}
            onClick={send("toggle")}
          >
            {playing ? <Pause /> : <Play />}
          </button>
        );
      case "Timeline":
        return (
          <label>
            <b>{time || "Awaiting scan"}</b>
            <input
              type="range"
              aria-label="Scan position"
              value={Math.min(index, Math.max(0, count - 1))}
              min="0"
              max={Math.max(0, count - 1)}
              disabled={count < 2}
              onChange={(e) => command("seek", e.target.valueAsNumber)}
            />
            <small>
              {count ? Math.min(index + 1, count) : 0} / {count}
            </small>
          </label>
        );
      case "Speed":
        return (
          <button title="Loop speed" onClick={send("speed")}>
            {d.speed} fps
          </button>
        );
    }
  };
  if (extended.has(name) && name !== "History")
    return <Feature {...{ store, command, tools, views, name, content }} />;
  const rows = individual
    ? [name]
    : group === "Tools"
      ? tools.map(([key]) => key)
      : controls[group as keyof typeof controls];
  const items = rows.filter(
    (k) => (individual || !model.getNodeById("dock-" + k)) && (k !== "Wipe" || views.length === 5),
  );
  return (
    <div className={"rd-content rd-" + group.toLowerCase() + (individual ? " rd-single" : "")}>
      {name === "History" && (
        <div className="rd-history">
          <strong>
            {site} · {product}
          </strong>{" "}
          <span>
            {scanAge(d.age)} · {d.status}
          </span>{" "}
          <button onClick={send("replay")}>
            <History /> Choose a case
          </button>
        </div>
      )}
      {!individual && group === "Station" && site && (
        <div className="rd-info">
          <strong>{product}</strong>
          <span>{d.status}</span>
          <small>{scanAge(d.age)}</small>
        </div>
      )}
      <div className={group === "Playback" ? "rd-transport" : "rd-grid"}>
        {items.map((key) => (
          <div
            key={key}
            data-control={key}
            draggable={editing && !individual && !stacked}
            onDragStart={(e) => {
              if (
                !editing ||
                individual ||
                stacked ||
                !layout.current ||
                e.target instanceof HTMLInputElement
              ) {
                document.body.classList.remove("rr-dragging-tab");
                e.preventDefault();
                return;
              }
              e.dataTransfer.setData("text/plain", key);
              e.dataTransfer.effectAllowed = "move";
              layout.current.addTabWithDragAndDrop(e.nativeEvent, tab(key));
            }}
          >
            {content(key)}
          </div>
        ))}
      </div>
      {name === "History" && (
        <div className="rd-history">
          <small>{d.span[0]}</small>
          <span>
            {count} scans · {d.bulletins.length ? d.bulletins[0][1] : d.warnings[1]}
          </span>
          <small>{d.span[1]}</small>
        </div>
      )}
      {!individual && group === "Views" && d.pin && (
        <button className="rd-pin" title="Clear pinned reading" onClick={send("clearPin")}>
          {d.pin}
          <X />
        </button>
      )}
      {!items.length && <small>Close a detached tab to put its button back here.</small>}
    </div>
  );
}

function ScanSummary({ store }: Pick<DockProps, "store">) {
  const { site, product, details, time } = useSyncExternalStore(store.subscribe, store.read);
  return (
    <span className="rd-summary">
      <b>{site ? product : "National"}</b>
      {[time, details?.live && scanAge(details?.age)].filter(Boolean).map((value) => " · " + value)}
      {details?.status && (
        <>
          {" "}
          · <em>{details.status}</em>
        </>
      )}
    </span>
  );
}

function sizeMapSplit(visible: Model, action: Parameters<Model["doAction"]>[0]) {
  const moving = action.type === Actions.MOVE_NODE && visible.getNodeById(action.data.fromNode);
  if (!(moving instanceof TabNode) && action.type !== Actions.ADD_TAB) return action;
  if (action.data.location === "center") return action;
  const target = visible.getNodeById(action.data.toNode);
  if (!(target instanceof TabSetNode) || target.getSelectedNode()?.getId() !== "dock-Map") return action;
  // A single control only needs a narrow strip next to the map.
  // Group the initial size with the split so one undo reverses both.
  const side = DockLocation.values.get(action.data.location);
  if (!side) return action;
  const horizontal = side === DockLocation.LEFT || side === DockLocation.RIGHT;
  const size = horizontal ? target.getRect().width : target.getRect().height;
  const name = moving instanceof TabNode ? moving.getName() : action.data.json?.name;
  const panel =
    panels.includes(name) ||
    extended.has(name) ||
    (moving instanceof TabNode && moving.getId().startsWith("canvas:"));
  const pixels = horizontal
    ? panel
      ? 300
      : 170
    : panel && name !== "Playback" && name !== "Views"
      ? 190
      : 102;
  const fraction = Math.min(0.5, pixels / Math.max(1, size));
  const total = target.getParent()?.getOrientation() === side.getOrientation() ? target.getWeight() : 100;
  let id: string;
  do id = "control-set-" + ++splitId;
  while (visible.getNodeById(id));
  visible.setOnCreateTabSet(() => ({ id }));
  return Actions.group([
    action,
    Actions.updateNodeAttributes(id, { weight: total * fraction }),
    Actions.updateNodeAttributes(target.getId(), { weight: total * (1 - fraction) }),
  ]);
}

type DeskData = Pick<DockProps, "store" | "command">;
const commandLabel = (name: string) => products[name as keyof typeof products] ?? name;
const AlertSelection = createContext<{ id: string; select: (id: string) => void }>({
  id: "",
  select: () => {},
});
const PlotSelection = createContext<{ plot: string; change: (plot: string) => void }>({
  plot: "profile",
  change: () => {},
});
function Feature({
  store,
  command,
  tools,
  views,
  name,
  content,
}: DeskData & Pick<DockProps, "tools" | "views"> & { name: string; content: (key: string) => ReactNode }) {
  const { details: d, site, product, time } = useSyncExternalStore(store.subscribe, store.read);
  const { id: selected, select: setSelected } = useContext(AlertSelection);
  const { plot, change: setPlot } = useContext(PlotSelection);
  if (!d) return null;
  const tool = (name: string) => tools.find(([k]) => k === name)?.[1];
  const call = (id: string, label: string) => (
    <button onClick={() => command(`tool:${id}`, 0)}>
      {label}
      <ChevronRight />
    </button>
  );
  const overlay = (i: number, label: string) => (
    <button key={label} aria-pressed={d.overlays[i]} onClick={() => command("overlay", i)}>
      {label}
      <small>{d.overlays[i] ? "On" : "Off"}</small>
    </button>
  );
  const pin = (
    <>
      <button aria-pressed={d.picking} onClick={() => command("pin", 0)}>
        <MapPin />
        {d.picking ? "Pick on the map" : d.pin ? "Move pin" : "Pin location"}
      </button>
      {d.pin && (
        <button onClick={() => command("clearPin", 0)}>
          Clear pin
          <X />
        </button>
      )}
    </>
  );
  const point = (
    <div>
      <strong>{d.pin ? "Analysis pin" : "Map center"}</strong>
      <p>{d.pin ?? d.point[1].toFixed(3) + "°, " + d.point[0].toFixed(3) + "°"}</p>
    </div>
  );
  const alerts = d.bulletins;
  const active = alerts.find((a) => a[6] === selected) ?? alerts[0];
  const bulletin = active && (
    <button
      className="rd-event"
      style={{ borderLeftColor: "rgb(" + active[3].join() + ")" }}
      onClick={() => command(`alert:${active[0]}`, 0)}
    >
      <strong>{active[1]}</strong>
      {active[2] && <small>{active[2]}</small>}
    </button>
  );
  const scale = (
    <label>
      Radar opacity · {d.opacity}%
      <input
        type="range"
        min="0"
        max="100"
        aria-label="Radar opacity"
        disabled={!site}
        value={d.opacity}
        onChange={(e) => command("opacity", e.currentTarget.valueAsNumber)}
      />
    </label>
  );
  const body = () => {
    switch (name) {
      case "Warnings":
        return (
          <>
            {alerts.slice(0, 5).map(([id, event, area, color, , , key]) => (
              <button
                className="rd-event"
                title={[event, area || id].join(" · ")}
                key={id}
                aria-pressed={key === active?.[6]}
                style={{ borderLeftColor: "rgb(" + color.join() + ")" }}
                onClick={() => setSelected(key)}
              >
                <strong>{event}</strong>
                <small>{area || id}</small>
              </button>
            ))}
            <button
              data-control="Warnings"
              onClick={() => command("warnings", 0)}
              aria-pressed={d.alertsOpen}
            >
              <TriangleAlert /> All warnings <small>{d.warnings[1]}</small>
            </button>
            {!active && <small>{d.warnings[2]}</small>}
          </>
        );
      case "Bulletin":
        return (
          <>
            <small>
              {d.warnings[1]} · {time}
            </small>
            {alerts.length > 1 && (
              <select
                aria-label="Select warning"
                value={active[6]}
                onChange={(e) => setSelected(e.target.value)}
              >
                {alerts.map(([id, label, area, , , , key]) => (
                  <option key={id} value={key}>
                    {label} · {area || id}
                  </option>
                ))}
              </select>
            )}
            {bulletin ?? <p>{d.warnings[2]}</p>}
            {active && (
              <>
                {active[4] && (
                  <div className="rd-fact">
                    Office <strong>{active[4]}</strong>
                  </div>
                )}
                {active[5] && (
                  <div className="rd-fact">
                    Expires <strong>{active[5]}</strong>
                  </div>
                )}
                <button className="rd-read" onClick={() => command(`alert:${active[0]}`, 0)}>
                  <BookOpen />
                  Read bulletin
                </button>
                <button onClick={() => command(`frame:${active[0]}`, 0)}>
                  <Scan />
                  Frame warning
                </button>
                <button aria-pressed={d.speaking} onClick={() => command(`speak:${active[0]}`, 0)}>
                  <Volume2 />
                  {d.speaking ? "Stop reading" : "Read aloud"}
                </button>
              </>
            )}
            {overlay(0, "Show polygons")}
          </>
        );
      case "Reports":
        return (
          <>
            {overlay(2, "Storm reports")}
            {call("menu.trends", "Storm trends")}
            {tool("SPC")}
          </>
        );
      case "Events":
        return (
          <>
            {content("Replay")}
            {content("Warnings")}
            {bulletin}
            {overlay(2, "Storm reports")}
          </>
        );
      case "Compare":
        return (
          <>
            {[...views.map(([name]) => name), "2D", "3D", "Pin"].map((k) => (
              <div key={k} data-control={k}>
                {content(k)}
              </div>
            ))}
            {d.pin && (
              <button className="rd-pin" onClick={() => command("clearPin", 0)}>
                {d.pin}
                <X />
              </button>
            )}
            {overlay(4, "Link maps")}
            {overlay(5, "Link times")}
            {overlay(6, "Same scan")}
          </>
        );
      case "Places":
        return (
          <>
            {tool("Places")}
            {content("Locate")}
            {point}
            {pin}
            {d.places.map(([id, label]) => (
              <button key={id} onClick={() => command(`place:${id}`, 0)}>
                <MapPin />
                {label}
              </button>
            ))}
          </>
        );
      case "Field tools":
        return (
          <>
            {tool("Field mode")}
            {call("draw.Measure", "Measure")}
            {call("draw.Storm track", "Storm track")}
            {call("field.Route", "Route")}
            {call("field.Offline", "Offline")}
            {tool("Map tools")}
          </>
        );
      case "Colors":
        return (
          <>
            {tool("Map & colors")}
            {content("Filter")}
            {scale}
          </>
        );
      case "Layers":
        return (
          <>
            <div data-control="Layers">{tool("Layers")}</div>
            {call("menu.browse", "Add layer")}
            {call("menu.active", "Manage active layers")}
            <small>MAP OVERLAYS</small>
            {overlay(0, "Warnings")}
            {overlay(1, "Radar sites")}
            {overlay(2, "Storm reports")}
            {overlay(3, "Range rings")}
            <small>WEATHER LAYERS</small>
            {["Storm tracks", "Observations", "Satellite", "Tropical", "Cameras", "Models"].map(
              (label, i) => (
                <button
                  key={label}
                  aria-pressed={d.layers[i]}
                  onClick={() =>
                    command(`tool:layers.${["Storm", "Obs", "Sat", "Tropical", "Cameras", "Models"][i]}`, 0)
                  }
                >
                  <Layers />
                  {label}
                  <ChevronRight />
                </button>
              ),
            )}
            {site && scale}
            {tool("Map & colors")}
          </>
        );
      case "Structure":
        return (
          <>
            <strong>
              {site} · {commandLabel(product)}
            </strong>
            <small>
              {time} · {d.source}
            </small>
            <div>
              {["2D", "3D"].map((k) => (
                <div key={k} data-control={k}>
                  {content(k)}
                </div>
              ))}
            </div>
            {content("Tilt")}
            <button onClick={() => setPlot("section")}>
              Draw section
              <ChevronRight />
            </button>
            <button onClick={() => setPlot("profile")}>
              Storm profile
              <ChevronRight />
            </button>
            {call("draw.Identify", "Inspect returns")}
            {pin}
          </>
        );
      case "Charts":
        return (
          <>
            <div>
              {["profile", "history", "section"].map((key) => (
                <button key={key} aria-pressed={plot === key} onClick={() => setPlot(key)}>
                  {key[0].toUpperCase() + key.slice(1)}
                </button>
              ))}
            </div>
            {site ? (
              <div key={plot} className="rd-region" data-panel={"plot:" + plot} />
            ) : (
              <small>Choose a station to sample radar.</small>
            )}
            {pin}
          </>
        );
      case "Pin":
        return (
          <>
            {point}
            {pin}
            {content("Locate")}
          </>
        );
      case "Forecast":
        return (
          <>
            <strong>{d.live ? "Current guidance" : "Replay selected"}</strong>
            <small>
              Current forecasts use the {d.pin ? "pin" : "map center"}. They are independent of replay time.
            </small>
            {call("menu.lab", "Compare models")}
            {call("menu.local", "Local forecast")}
            {tool("Forecast")}
          </>
        );
      case "Model time":
        return (
          <>
            {call("layers.Models", "Model and forecast hour")}
            {views[1]?.[1]}
            {call("menu.briefing", "Forecast briefing")}
          </>
        );
    }
  };
  return (
    <div className="rd-content rd-feature" data-feature={name}>
      {body()}
    </div>
  );
}

function ToolPicker({
  desk,
  close,
  productsOnly,
}: {
  desk: DockProps;
  close: () => void;
  productsOnly: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState("");
  const { command, catalog, store, tools, views } = desk;
  const { product, site } = useSyncExternalStore(store.subscribe, store.read);
  useLayoutEffect(() => {
    const popup = ref.current!;
    popup.showModal();
    if (!productsOnly) desk.requestCatalog();
    return () => popup.close();
  }, []);
  const matches = (name: string) =>
    query
      .toLowerCase()
      .trim()
      .split(/\s+/)
      .every((w) => name.toLowerCase().includes(w));
  const entries = catalog.filter(
    ([id, g, label]) => g !== "Toolbar" && id !== "menu.product" && matches([id, g, label].join(" ")),
  );
  return (
    <dialog
      ref={ref}
      aria-label={productsOnly ? "Radar products" : "All tools"}
      className="rd-search"
      onCancel={close}
      onClick={(e) => {
        if (e.target === e.currentTarget) close();
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape" && !e.nativeEvent.isComposing) {
          e.preventDefault();
          close();
        }
      }}
    >
      <div>
        <div className="rd-search-title">
          <strong>{productsOnly ? "Radar products" : "All tools"}</strong>
          <button aria-label="Close" onClick={close}>
            <X />
          </button>
        </div>
        <label>
          <Search />
          <input
            autoFocus
            type="search"
            placeholder="Search tools and products"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
        <div
          className="rd-results"
          onClick={(e) => {
            if ((e.target as HTMLElement).closest("button,a")) close();
          }}
        >
          {!productsOnly &&
            [...views, ...tools].filter(([name]) => matches(name)).map(([, button]) => button)}
          {site &&
            Object.entries(products)
              .filter(([code, name]) => matches(name + " " + code))
              .map(([code, name]) => (
                <button
                  key={code}
                  aria-pressed={code === product}
                  onClick={() => command(code as Command, 0)}
                >
                  <b>{code}</b>
                  {name}
                </button>
              ))}
          {!productsOnly &&
            entries.map(([id, g, name]) => (
              <button key={id} onClick={() => command(`tool:${id}`, 0)}>
                {name}
                <small>{g}</small>
              </button>
            ))}
          <p className="rd-no-results">No matching tools</p>
        </div>
      </div>
    </dialog>
  );
}

function Status({ store, command }: DeskData) {
  const { site, details: d } = useSyncExternalStore(store.subscribe, store.read);
  if (!d) return null;
  return (
    <>
      {site && (
        <button className="rd-site" title="Choose radar station" onClick={() => command("site", 0)}>
          <RadioTower />
          {site}
          <ChevronDown />
        </button>
      )}
      {site && (
        <button
          title="Choose a date or past storm"
          className={d.live ? "rd-live rd-archive" : "rd-date"}
          aria-label={d.live ? "Go to archive" : undefined}
          aria-expanded={d.replayOpen}
          onClick={() => command("replay", 0)}
        >
          <History />
          {d.live ? (
            <span><span>Go to </span>archive</span>
          ) : (
            <>
              Replay<span> · {scanAge(d.age)}</span>
            </>
          )}
        </button>
      )}
      {(!d.live || !d.status.startsWith("LIVE")) && (
        <button className={d.live ? "rd-latest" : "rd-live"} onClick={() => command("live", 0)}>
          {d.live ? "Latest" : "Go live"}
        </button>
      )}
    </>
  );
}
function Alerts({ store, command, detailed = false }: DeskData & { detailed?: boolean }) {
  const { details: d } = useSyncExternalStore(store.subscribe, store.read);
  if (!d) return null;
  const [count, detail, hint] = d.warnings;
  const total = count ?? (detail === "Archive" ? d.alertTotal || null : null);
  const status = total === null ? detail : `${total} · ${detail}`;
  return (
    <button
      className="rd-alert"
      title={hint}
      aria-label="Warnings"
      aria-description={status}
      aria-pressed={d.alertsOpen}
      onClick={() => command("warnings", 0)}
    >
      <TriangleAlert />
      <span>Warnings</span>{" "}
      {detailed ? <span className="rd-feed">{status}</span> : total ?? detail}
    </button>
  );
}
function MapActions({
  desk,
  expand,
  expanded,
  products,
  showScale,
}: {
  desk: DockProps;
  expand: () => void;
  expanded: boolean;
  products: () => void;
  showScale: boolean;
}) {
  const { store, command } = desk;
  const { site, product, details: d } = useSyncExternalStore(store.subscribe, store.read);
  if (!site || !d || !desk.single || d.replayOpen || desk.canvasPanels.names.length) return null;
  return createPortal(
    <div className="rd-hud">
      <div className="rd-readout">
        <button onClick={products}>
          <b>{product}</b>
          <span>{commandLabel(product)}</span>
          <ChevronDown />
        </button>
        <button title="Source and tilt" onClick={() => command("detail", 0)}>
          {d.tilt}
        </button>
        {showScale && d.legend && <Scale {...desk} />}
      </div>
      <div className="rd-map-nav">
        <button title={expanded ? "Show panels" : "Expand radar"} onClick={expand}>
          {expanded ? <Minimize2 /> : <Maximize2 />}
        </button>
        <button title="Zoom in" aria-keyshortcuts="Z PageUp" onClick={() => command("zoomIn", 0)}>
          <Plus />
        </button>
        <button title="Zoom out" aria-keyshortcuts="X PageDown" onClick={() => command("zoomOut", 0)}>
          <Minus />
        </button>
        <button title="Locate with GPS" disabled={d.locating} onClick={() => command("locate", 0)}>
          <LocateFixed />
        </button>
        {!d.raised && !!d.bearing && (
          <button
            title={`Face north · Bearing ${Math.round(d.bearing) % 360}°`}
            aria-label="Face north"
            onClick={() => command("flat", 0)}
          >
            <svg aria-hidden="true" viewBox="0 0 16 16" style={{ transform: `rotate(${-d.bearing}deg)` }}>
              <path d="M8 0 13 8H3Z" fill="var(--he-selection, #39ff14)" />
              <path d="M8 16 13 8H3Z" fill="currentColor" />
            </svg>
          </button>
        )}
      </div>
      <div className="rd-projection">
        {["2D", "3D"].map((label, i) => (
          <button
            key={label}
            title={i ? undefined : flatHint}
            aria-pressed={!!i === d.raised}
            onClick={() => command(i ? "3d" : "flat", 0)}
          >
            {label}
          </button>
        ))}
      </div>
    </div>,
    document.body,
  );
}

function panelLabel(name: string, national: boolean) {
  if (national && name === "Products") return "National controls";
  if (national && (name === "Playback" || name === "History")) return "Model playback";
  return name;
}

const sides = [
  ["top", "Above", ArrowUp],
  ["left", "Left", ArrowLeft],
  ["center", "Tab", Plus],
  ["right", "Right", ArrowRight],
  ["bottom", "Below", ArrowDown],
] as const;
type InspectorProps = {
  desk: DockProps;
  model: Model;
  layout: React.RefObject<ILayoutApi | null>;
  target?: string;
  current?: Workspace;
  onStack: (left: boolean) => void;
  reset: () => void;
  leave: (fn: () => void) => void;
  pins: number[];
  commit: (pins: number[]) => void;
  collapse: () => void;
};
function Inspector({
  desk,
  model,
  layout,
  target,
  current,
  onStack,
  reset,
  leave,
  pins,
  commit,
  collapse,
}: InspectorProps) {
  const [page, setPage] = useState("Panels");
  const [query, setQuery] = useState("");
  const [item, select] = useState("");
  const [which, choose] = useState(target);
  const [hover, highlight] = useState("");
  const [notice, say] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const map = model.getNodeById("dock-Map")!.getParent()!;
  const groups: TabSetNode[] = [];
  model.visitNodes((n) => {
    if (n instanceof TabSetNode && n.getLayoutId() === map.getLayoutId() && n.getChildren().length)
      groups.push(n);
  });
  const dest = groups.find((g) => g.getId() === (which ?? map.getId()));
  const node = model.getNodeById("dock-" + item);
  const pinned = node instanceof TabNode && node.isPinned();
  const same = !!dest && node?.getParent() === dest;
  function can(side: string) {
    if (!dest || !item || pinned) return false;
    if (side === "center") return dest !== map && !same;
    return !same || dest.getChildren().length > 1;
  }
  function put(side: string) {
    if (!item || pinned) return;
    const id = "dock-" + item;
    const drawer = side.startsWith("drawer-");
    if (side === "float") {
      if (node) model.doAction(Actions.popoutTab(id, "float"));
      else
        model.doAction(
          Actions.createPopout(
            { type: "row", children: [group([item], 100)] },
            { x: 36, y: 62, width: 310, height: 235 },
            "float",
          ),
        );
    } else {
      if (!drawer && !can(side)) return;
      const to = drawer ? "border_" + side.slice(7) : dest!.getId();
      const where = DockLocation.values.get(side) ?? DockLocation.CENTER;
      const action = node
        ? Actions.moveNode(id, to, where, -1, !drawer)
        : Actions.addTab(tab(item), to, where, -1, !drawer);
      model.doAction(sizeMapSplit(model, action));
      model.setOnCreateTabSet(() => ({}));
    }
    highlight("");
    say(item + " " + (node ? "moved" : "added"));
  }
  useLayoutEffect(() => {
    if (target) input.current?.focus();
    return () => document.body.classList.remove("rr-dragging-tab");
  }, []);
  const national = desk.nationalView;
  const mapConfig = (model.getNodeById("dock-Map") as TabNode).getConfig();
  const primary = [
    "Playback",
    "Station",
    "Products",
    "Warnings",
    "Views",
    "Scale",
    ...features,
    "Layers",
    "Places",
    "Pin",
    "Forecast",
    "Tools",
  ];
  const sections = Object.entries({ Panels: primary, ...controls })
    .map(([section, keys]) => ({
      section,
      keys: keys.filter(
        (k) =>
          (section === "Panels" || !primary.includes(k)) &&
          (k !== "Wipe" || desk.views.length === 5) &&
          (panelLabel(k, national) + " " + commandLabel(k) + " " + k)
            .toLowerCase()
            .includes(query.trim().toLowerCase()),
      ),
    }))
    .filter((s) => s.keys.length);
  function preview() {
    if (!hover || !dest || !can(hover)) return;
    const area = document.querySelector(".rd-layout > .flexlayout__layout")?.getBoundingClientRect();
    if (!area) return;
    const r = dest.getRect();
    const across = hover === "left" || hover === "right",
      down = hover === "top" || hover === "bottom";
    const w = across
      ? Math.min(r.width / 2, dest === map ? (primary.includes(item) ? 300 : 170) : Infinity)
      : r.width;
    const h = down
      ? Math.min(
          r.height / 2,
          dest === map
            ? primary.includes(item) && !["Playback", "Views"].includes(item)
              ? 190
              : 102
            : Infinity,
        )
      : r.height;
    return createPortal(
      <div
        className="rd-preview"
        style={{
          left: area.left + r.x + (hover === "right" ? r.width - w : 0),
          top: area.top + r.y + (hover === "bottom" ? r.height - h : 0),
          width: w,
          height: h,
        }}
      >
        {item} · {sides.find(([key]) => key === hover)?.[1]}
      </div>,
      document.body,
    );
  }
  return (
    <aside className="rd-inspector" aria-label="Edit layout">
      <div className="rd-search-title">
        <strong>Edit layout</strong>
        <button aria-label="Collapse editor" title="Collapse editor" onClick={collapse}>
          <X />
        </button>
      </div>
      <nav>
        {["Panels", "Shortcuts", "Workspace"].map((tab) => (
          <button key={tab} aria-pressed={page === tab} onClick={() => setPage(tab)}>
            {tab}
          </button>
        ))}
      </nav>
      {page === "Shortcuts" ? (
        desk.shortcuts(pins, commit)
      ) : page === "Workspace" ? (
        <div className="rd-manage">
          <small>Arrange all panels</small>
          <div>
            <button title="Stack panels on left" onClick={() => onStack(true)}>
              <PanelLeft /> Left
            </button>
            <button title="Stack panels on right" onClick={() => onStack(false)}>
              <PanelRight /> Right
            </button>
          </div>
          <button title={"Reset " + (current?.name ?? "My dock")} onClick={reset}>
            <RotateCcw /> Restore this template
          </button>
          <small>Expanded 3D controls</small>
          <div>
            {[false, true].map((dockDetails) => (
              <button
                key={String(dockDetails)}
                aria-pressed={!!mapConfig?.dockDetails === dockDetails}
                onClick={() =>
                  model.doAction(
                    Actions.updateNodeAttributes("dock-Map", {
                      config: { ...mapConfig, dockDetails },
                    }),
                  )
                }
              >
                {dockDetails ? "Dock panel" : "Float on map"}
              </button>
            ))}
          </div>
          <small>Switch workspaces</small>

          <button onClick={() => leave(desk.close)}>Full map</button>
          {Object.entries({
            saved: "Saved layouts",
            layout: "Map profile",
            library: "Tool library",
            touch: "Touch layout",
            charts: "Charts",
          }).map(([id, label]) => (
            <button key={id} onClick={() => leave(() => desk.route(id))}>
              {label}
              <ChevronRight />
            </button>
          ))}
        </div>
      ) : (
        <>
          <label>
            <Search />
            <input
              ref={input}
              placeholder="Find a panel or control"
              aria-label="Find a panel or control"
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </label>
          <div className="rd-picker-list">
            {!sections.length && <p>No matching panels or controls</p>}
            {sections.map(({ section, keys }) => (
              <div key={section}>
                {section !== "Panels" && <h4>{section}</h4>}
                {keys.map((name) => {
                  const present = model.getNodeById("dock-" + name);
                  const fixed = present instanceof TabNode && present.isPinned();
                  return (
                    <button
                      key={name}
                      data-add={name}
                      aria-pressed={item === name}
                      draggable={!fixed}
                      onClick={() => {
                        select(name);
                        say("");
                      }}
                      onDragStart={(e) => {
                        if (fixed || !layout.current) {
                          e.preventDefault();
                          return;
                        }
                        e.dataTransfer.setData("text/plain", name);
                        e.dataTransfer.effectAllowed = "move";
                        document.body.classList.add("rr-dragging-tab");
                        if (present instanceof TabNode)
                          layout.current.moveTabWithDragAndDrop(e.nativeEvent, present);
                        else layout.current.addTabWithDragAndDrop(e.nativeEvent, tab(name));
                      }}
                      onDragEnd={() => document.body.classList.remove("rr-dragging-tab")}
                    >
                      <GripVertical />
                      {products[name as keyof typeof products] ?? panelLabel(name, national)}
                      {fixed ? <Pin /> : present ? <Check /> : <Plus />}
                    </button>
                  );
                })}
              </div>
            ))}
          </div>
          <div className="rd-place">
            <strong>{item ? (node ? "Move " : "Add ") + commandLabel(item) : "Choose a panel"}</strong>
            <label>
              Target
              <select
                aria-label="Panel target"
                value={dest?.getId() ?? ""}
                onChange={(e) => choose(e.target.value)}
              >
                {!dest && (
                  <option value="" disabled>
                    Choose target
                  </option>
                )}
                {groups.map((g) => (
                  <option key={g.getId()} value={g.getId()}>
                    {g.getSelectedNode()?.getName() ?? g.getChildren()[0]?.getId()}
                  </option>
                ))}
              </select>
            </label>
            <div className="rd-pad">
              {sides.map(([key, label, Icon]) => (
                <button
                  key={key}
                  data-side={key}
                  style={{ gridArea: key }}
                  disabled={!can(key)}
                  onFocus={() => highlight(key)}
                  onMouseEnter={() => highlight(key)}
                  onBlur={() => highlight("")}
                  onMouseLeave={() => highlight("")}
                  onClick={() => put(key)}
                >
                  <Icon />
                  {key === "center" && dest === map ? "Map" : label}
                </button>
              ))}
            </div>
            {item && (
              <div className="rd-extra">
                {node && node.getParent() instanceof TabSetNode && (
                  <button onClick={() => model.doAction(Actions.setTabPinned(node.getId(), !pinned))}>
                    {pinned ? "Unpin" : "Pin tab"}
                  </button>
                )}
                {node && !pinned && (
                  <button onClick={() => model.doAction(Actions.deleteTab(node.getId()))}>Hide</button>
                )}
                {!pinned && (
                  <select value="" aria-label="More destinations" onChange={(e) => put(e.target.value)}>
                    <option value="" disabled>
                      More…
                    </option>
                    {node?.getLayoutId() === map.getLayoutId() || !node ? (
                      <option value="float">Float</option>
                    ) : null}
                    {["left", "right", "bottom"].map((side) => (
                      <option key={side} value={"drawer-" + side}>
                        {side} drawer
                      </option>
                    ))}
                  </select>
                )}
              </div>
            )}
            <small aria-live="polite">
              {notice ||
                (pinned
                  ? "Unpin to move this tab."
                  : !dest
                    ? "Choose a target to continue."
                    : dest === map
                      ? "Choose a side or drag a panel. Select another target to group tabs."
                      : "Choose Tab to group, or a side to split.")}
            </small>
            {preview()}
          </div>
        </>
      )}
    </aside>
  );
}

function collectPanels(model: Model, left: boolean, id?: string) {
  const all: ReturnType<typeof tab>[] = [];
  model.visitNodes((n) => {
    if (n instanceof TabNode && n.getId().startsWith("dock-") && n.getId() !== "dock-Map")
      all.push({ ...tab(n.getName()), ...(n.isPinned() ? { pinned: true } : {}) });
  });
  if (!all.length) return model;
  // The user's original dock has a familiar vertical stack. Keep its
  // arrangement when all of the original seven panels are present.
  if (
    !id &&
    all.length === panels.length - 1 &&
    all.every((t) => panels.includes(t.name as Panel) && !("pinned" in t))
  )
    return preset(left);
  const groups: IJsonTabSetNode[] = [];
  const count = Math.min(3, all.length);
  for (let i = 0; i < count; i++) {
    const items = all
      .filter((_, j) => j % count === i)
      .sort((a, b) => Number("pinned" in b) - Number("pinned" in a));
    groups.push({ ...group([], 100 / count), children: items });
  }
  const children = [
    group(["Map"], 76, 0, workspace(id ?? null)),
    { type: "row", weight: 24, children: groups },
  ];
  return Model.fromJson({
    global,
    borders: drawers(),
    layout: { type: "row", id, children: left ? children.reverse() : children },
  });
}

// The template dialog may restore its trigger while closing. A slow paint
// must not take focus back from a newly focused grip, slider or text field.
function restoreMapFocus() {
  requestAnimationFrame(() => {
    if (document.activeElement === document.body || document.activeElement?.matches(".rd-templates"))
      document.getElementById("hookecho")?.focus({ preventScroll: true });
  });
}

export function RadarWorkspace(props: DockProps) {
  const { profile, close, customize } = props;
  const layout = useRef<ILayoutApi>(null);
  const [layoutAnchor, setLayoutAnchor] = useState<HTMLButtonElement | null>(null);
  const [selectedAlert, selectAlert] = useState("");
  const [plot, choosePlot] = useState("profile");
  const cancelToMap = useRef(props.fromMap);
  const history = useUndo(
    () =>
      restore(
        profile,
        props.initialTemplate === undefined ? lastTemplate(profile) : workspace(props.initialTemplate),
      ),
    {
      maxBufferSize: 40,
      ignoreActionTypes: [Actions.SET_ACTIVE_TABSET, Actions.SELECT_TAB, Actions.MAXIMIZE_TOGGLE],
    },
  );
  const model = history.model!;
  const current = workspace(model.getRootRow()!.getId());
  const template = current && "tiles" in current ? current : undefined;
  const layoutName = current?.name ?? "My dock";
  const original = useRef<IJsonModel>(null!);
  if (!original.current) original.current = model.toJson();
  // A toolbar gesture is consumed once, after FlexLayout attaches the undo listener.
  // Reopening the layout or switching templates must never replay that gesture.
  useLayoutEffect(() => {
    const request = props.takeTarget();
    if (!request) return;
    const { name, x, y } = request;
    const id = "dock-" + name;
    const node = model.getNodeById(id);
    if (node instanceof TabNode && (x == null || y == null || node.isPinned())) {
      if (!node.isSelected()) model.doAction(Actions.selectTab(id));
    } else if (node) {
      model.doAction(Actions.popoutTab(id, "float"));
    } else if (x != null && y != null) {
      model.doAction(
        Actions.createPopout(
          { type: "row", children: [group([name], 100)] },
          {
            x: Math.max(0, Math.min(x - 105, innerWidth - 210)),
            y: Math.max(0, Math.min(y - 110, innerHeight - 190)),
            width: 210,
            height: 140,
          },
          "float",
        ),
      );
    } else {
      const map = model.getNodeById("dock-Map")!.getParent()!;
      model.doAction(sizeMapSplit(model, Actions.addTab(tab(name), map.getId(), DockLocation.BOTTOM, -1)));
    }
  }, []);
  // Navigation can become ready after the saved layout mounts.
  const { enterTemplate, viewReady } = props;
  useLayoutEffect(() => {
    if (viewReady || !current) enterTemplate(current?.id);
  }, [current, enterTemplate, viewReady]);
  const [editing, setEditing] = useState(
    () =>
      props.initialTemplate === "flex" ||
      (!current && props.initialTemplate === undefined && !opensTemplate(profile)),
  );
  const [realtime, setRealtime] = useState(true);
  const [rail, setRail] = useState(true);
  const [picker, setPicker] = useState<{ id?: string; key: number }>({ key: 0 });
  const [search, setSearch] = useState<"all" | "products">();
  const [leaving, setLeaving] = useState<() => void>();
  const inUse = !editing;
  const dockHost = useRef<HTMLDivElement>(null);
  const header = useRef<HTMLElement>(null);
  // Immediately after a touch drag Chromium can omit the synthetic mouse
  // click. Only commit a single-finger tap that ends on its starting button.
  useLayoutEffect(() => {
    const bar = header.current!;
    let start: Touch | undefined;
    const begin = (e: TouchEvent) => {
      start = e.touches.length === 1 ? e.touches[0] : undefined;
    };
    const end = (e: TouchEvent) => {
      const first = start;
      start = undefined;
      const last = e.changedTouches[0];
      if (
        !e.cancelable ||
        !first ||
        !last ||
        first.identifier !== last.identifier ||
        Math.hypot(last.clientX - first.clientX, last.clientY - first.clientY) > 9
      )
        return;
      const target = first.target instanceof Element ? first.target.closest("button") : null;
      if (
        !target ||
        target.disabled ||
        !target.contains(document.elementFromPoint(last.clientX, last.clientY))
      )
        return;
      e.preventDefault();
      target.click();
    };
    bar.addEventListener("touchstart", begin, { passive: true });
    bar.addEventListener("touchend", end, { passive: false });
    return () => {
      bar.removeEventListener("touchstart", begin);
      bar.removeEventListener("touchend", end);
    };
  }, []);
  const mapNode = model.getNodeById("dock-Map") as TabNode;
  const draftPins = mapNode.getConfig()?.pins as number[] | undefined;
  function setDraftPins(pins: number[]) {
    model.doAction(Actions.updateNodeAttributes("dock-Map", { config: { ...mapNode.getConfig(), pins } }));
  }
  function openPicker(id?: string) {
    setRail(true);
    setPicker((p) => ({ id, key: p.key + 1 }));
  }
  useLayoutEffect(() => {
    if (editing && dockHost.current) return touchDock(dockHost.current);
  }, [editing]);
  function startEdit() {
    if (expanded) toggleMap();
    original.current = model.toJson();
    history.reset();
    openPicker();
    setEditing(true);
  }
  function finish(commit: boolean, leavingWorkspace = false) {
    if (cancelToMap.current && !commit && !leavingWorkspace) {
      close();
      return;
    }
    cancelToMap.current = false;
    if (expanded) toggleMap();
    if (!commit) history.setModel(Model.fromJson(original.current));
    else {
      if (draftPins) {
        props.savePins(draftPins);
        model.doAction(
          Actions.updateNodeAttributes("dock-Map", { config: cameraConfig(mapNode.getConfig()) }),
        );
      }
      history.reset();
    }
    setLeaving(undefined);
    setEditing(false);
    restoreMapFocus();
  }
  function leave(next: () => void) {
    if (history.canUndo || draftPins) setLeaving(() => next);
    else {
      finish(true);
      next();
    }
  }
  useLayoutEffect(() => {
    function keyboard(e: KeyboardEvent) {
      if (layoutAnchor || search || document.querySelector("dialog[open]")) return;
      const typing =
        e.target instanceof HTMLElement && e.target.closest("input,select,textarea,[contenteditable=true]");
      if (editKey(e)) editing ? finish(true) : startEdit();
      else if (editing && !typing && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z")
        e.shiftKey ? history.redo() : history.undo();
      else if (
        editing &&
        !typing &&
        !props.canvasPanels.names.length &&
        e.key === "Escape" &&
        !document.body.classList.contains("rr-dragging-tab")
      )
        finish(false);
      else return;
      e.preventDefault();
      e.stopPropagation();
    }
    window.addEventListener("keydown", keyboard, true);
    return () => window.removeEventListener("keydown", keyboard, true);
  });
  function pickLayout(item?: Workspace | null) {
    setLayoutAnchor(null);
    const next = () => (item === null ? close() : applyLayout(item));
    if (editing && (history.canUndo || draftPins)) setLeaving(() => next);
    else next();
  }
  function applyLayout(item?: Workspace) {
    cancelToMap.current = false;
    setLayoutAnchor(null);
    const next = item === current && !editing ? model : restore(profile, item);
    original.current = next.toJson();
    history.setModel(next);
    setEditing(item === flexDesk);
    openPicker();
    restoreMapFocus();
  }
  function replace(next: Model, reset = false) {
    if (next === model) return;
    // Keep the shortcut draft in the map tab so FlexLayout undoes both kinds of edit.
    const config = reset ? { pins: draftPins } : mapNode.getConfig();
    if (config) next.doAction(Actions.updateNodeAttributes("dock-Map", { config }));
    model.doAction(Actions.group([]));
    history.setModel(next, false);
  }
  const [minimum, setMinimum] = useState<{ width: number; height: number }>();
  const stacked = inUse && !!minimum && !props.canvasPanels.names.length;
  const compact = useMemo(() => {
    const tabs: string[] = [];
    model.visitNodes((n) => {
      if (n instanceof TabNode && n.getId().startsWith("dock-") && n.getId() !== "dock-Map")
        tabs.push(n.getName());
    });
    const m = compactDesk(current?.id, tabs);
    m.setOnAllowDrop(() => false);
    return m;
  }, [model, current, stacked]);
  // Keep editing the original tree at its minimum size. The compact
  // read-only model is only for viewing, never a replacement for user edits.
  useLayoutEffect(() => {
    const fit = () => {
      const rect = dockHost.current?.getBoundingClientRect();

      const measure = (row: IJsonRowNode, vertical = false): number[] => {
        const sizes = row.children!.map((n) =>
          n.type === "row"
            ? measure(n as IJsonRowNode, !vertical)
            : [(n as IJsonTabSetNode).minWidth ?? 134, (n as IJsonTabSetNode).minHeight ?? 88],
        );
        return [0, 1].map((axis) => {
          const values = sizes.map((pair) => pair[axis]);
          return axis === Number(vertical) ? values.reduce((a, b) => a + b + 7) : Math.max(...values);
        });
      };
      const { layout, borders } = model.toJson();
      const [w, h] = measure(layout);
      const rails = borders?.filter((border) => border.children?.length) ?? [];
      const sides = rails.filter((border) => border.location !== "bottom").length;
      const bottom = rails.length > sides;
      const width = w + sides * 28;
      const height = h + (bottom ? 26 : 0);
      setMinimum(
        width > (rect?.width ?? innerWidth) || height > (rect?.height ?? innerHeight - 56)
          ? { width, height }
          : undefined,
      );
    };
    fit();
    const observer = new ResizeObserver(fit);
    if (dockHost.current) observer.observe(dockHost.current);
    window.addEventListener("resize", fit);
    // Split weights do not change the minimum space required by the tree.
    // Avoid walking and serializing every panel for every pointer movement.
    const changed = (action: Parameters<typeof model.doAction>[0]) => {
      if (
        !action.isAdjusting() &&
        action.type !== Actions.SET_ACTIVE_TABSET &&
        action.type !== Actions.SELECT_TAB
      )
        fit();
    };
    model.addChangeListener(changed);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", fit);
      model.removeChangeListener(changed);
    };
  }, [model]);
  const visible = stacked ? compact : model;
  useCanvasTabs(model, props.canvasPanels.names, storageKey(profile, current), small(), editing);
  // The radar can move to any edge, but it always owns its split.
  // Never put the canvas behind a tab, into a drawer or in a floating window.
  useLayoutEffect(() => {
    const map = model.getNodeById("dock-Map")!;
    const owner = map.getParent()!;
    model.setOnAllowDrop((node, drop) => {
      if (
        node.getId().startsWith("canvas:") ||
        node.getChildren().some((n) => n.getId().startsWith("canvas:"))
      )
        return (
          drop.node instanceof TabSetNode &&
          drop.node.getLayoutId() === owner.getLayoutId() &&
          (drop.location !== DockLocation.CENTER || drop.node !== owner)
        );
      if (node !== map && node !== owner) return true;
      return (
        drop.node !== owner &&
        drop.location !== DockLocation.CENTER &&
        drop.node.getLayoutId() === owner.getLayoutId()
      );
    });
  }, [model]);
  const mark = (window as Window & { __interfaceUrls?: { mark?: string } }).__interfaceUrls?.mark;
  const maximized = visible.getMaximizedTabset();
  const focusedId = maximized?.getSelectedNode()?.getId();
  const expanded = !!maximized;
  function toggleMap() {
    const parent = visible.getNodeById("dock-Map")!.getParent()!;
    visible.doAction(Actions.maximizeToggle(maximized?.getId() ?? parent.getId()));
  }
  const [temporary, setTemporary] = useState(false);
  useLayoutEffect(() => {
    if (editing) return;
    const save = () => {
      const { layout, subLayouts, borders } = persistentModel(model);
      const saved = writeLayout(
        storageKey(profile, current),
        JSON.stringify({
          ...layout,
          subLayouts,
          borders,
          closed: panels.filter((name) => !model.getNodeById("dock-" + name)),
        }),
      );
      const selected = writeLayout(activeKey(profile), current?.id ?? "");
      const remembered = rememberTemplate(profile, true);
      setTemporary(!saved || !selected || !remembered);
    };
    const listener = (action: Parameters<typeof model.doAction>[0]) => {
      if (
        !action.isAdjusting() &&
        action.type !== Actions.SET_ACTIVE_TABSET &&
        action.type !== Actions.MAXIMIZE_TOGGLE
      )
        save();
    };
    save();
    model.addChangeListener(listener);
    return () => model.removeChangeListener(listener);
  }, [model, profile, current, editing]);
  const [, redraw] = useState(0);
  useLayoutEffect(() => {
    const changed = (action: Parameters<typeof model.doAction>[0]) => {
      if (!action.isAdjusting() && action.type !== Actions.SET_ACTIVE_TABSET) redraw((i) => i + 1);
    };
    visible.addChangeListener(changed);
    return () => visible.removeChangeListener(changed);
  }, [visible]);
  const scale = visible.getNodeById("dock-Scale");
  const playback = visible.getNodeById("dock-Playback") ?? visible.getNodeById("dock-History");
  const playbackVisible = !expanded && playback instanceof TabNode && playback.isSelected();
  // Keep catalog search on the Tools strip even when another tab is selected.
  const toolsStrip = visible.getNodeById("dock-Tools")?.getParent();
  const searchStrip = expanded && maximized !== toolsStrip ? undefined : toolsStrip;
  const toolSearch = (
    <button
      key="tool-search"
      className="rd-all"
      title="Search tools and products"
      aria-label="Search tools and products"
      aria-haspopup="dialog"
      onClick={() => setSearch("all")}
    >
      <Search />
    </button>
  );
  // Keep the header shortcut when Station is covered, popped out or split into individual tabs.
  const station = visible.getNodeById("dock-Station");
  const stationWarnings =
    station instanceof TabNode &&
    station.isSelected() &&
    station.getLayoutId() === visible.getRootRow()!.getLayoutId() &&
    (!expanded || focusedId === station.getId()) &&
    !visible.getNodeById("dock-Warnings");
  // National reuses the station panel slots. When another tab covers one,
  // the controls fall back to the header or the map so playback stays accessible.
  const productsTab = visible.getNodeById("dock-Products");
  const nationalProducts =
    props.nationalView && !expanded && productsTab instanceof TabNode && productsTab.isSelected();
  const nationalPlayback = props.nationalView && playbackVisible;
  // FlexLayout keeps inactive tab contents mounted. Release the portal
  // destination on deselection, even when its DOM ref is still connected.
  const [railHost, setRailHost] = useState<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    props.railSlot(nationalPlayback ? railHost : null);
    return () => props.railSlot(null);
  }, [nationalPlayback, railHost, props.railSlot]);
  function content(name: string | undefined) {
    if (name === "Products" && nationalProducts)
      return <div className="rn-slot rd-national" ref={props.nationalSlot} />;
    if ((name === "Playback" || name === "History") && nationalPlayback)
      return <div className="rn rd-rail-slot" ref={setRailHost} />;
    if (name === "Map") return <MapSlot panels={props.canvasPanels} />;
    if (name?.startsWith("canvas:")) return <div className="rd-region" data-panel={name.slice(7)} />;
    if (name === "Scale") return <Scale {...props} />;
    if (name) return <PanelBody {...props} model={visible} name={name} stacked={stacked} layout={layout} />;
  }
  return createPortal(
    <section
      className="rd-workspace"
      aria-label="Dock panels"
      data-panel-focus={
        (focusedId && focusedId !== "dock-Map" && !focusedId.startsWith("canvas:")) || undefined
      }
      data-template-id={current?.id}
      data-stacked={!!minimum || undefined}
      data-inspector={(editing && rail) || undefined}
      data-mode={inUse ? "use" : "edit"}
    >
      <style>{dark}</style>
      <style>{styles}</style>
      {layoutAnchor && (
        <TemplatePicker
          anchor={layoutAnchor}
          current={template}
          onFlex={current === flexDesk ? undefined : () => pickLayout(flexDesk)}
          onClose={() => setLayoutAnchor(null)}
          onPick={(item) => pickLayout(item)}
          onFullMap={() => pickLayout(null)}
          onCustomize={() => {
            setLayoutAnchor(null);
            if (editing) leave(customize);
            else customize();
          }}
        />
      )}
      <header ref={header}>
        <div className="rd-logo">
          {mark ? <img src={mark} alt="" /> : <RadioTower />}
          HOOKECHO
        </div>
        <button
          type="button"
          className="rd-templates"
          aria-label={`Choose a radar layout · ${layoutName} in use`}
          aria-haspopup="dialog"
          aria-expanded={!!layoutAnchor}
          title={`Change layout · ${layoutName}`}
          onClick={(event) => {
            // End any active voice turn while keeping the header buttons in place.
            window.dispatchEvent(new Event("hookecho-voice-reset"));
            if (inUse && expanded) toggleMap();
            setLayoutAnchor(event.currentTarget);
          }}
        >
          <LayoutMap template={template} />
          <ChevronDown aria-hidden="true" />
        </button>
        {inUse ? (
          <>
            <Status {...props} />
            {temporary || stacked ? (
              <span className="rd-warning">
                {temporary ? "Storage unavailable · session only" : "Panels stacked to fit"}
              </span>
            ) : (
              <ScanSummary store={props.store} />
            )}
            {!nationalProducts && <div className="rn-slot" ref={props.nationalSlot} />}
            {!stationWarnings && <Alerts {...props} />}
            {(!props.single || props.canvasPanels.names.length > 0) && (
              <button
                className="rd-expand"
                onClick={toggleMap}
                aria-pressed={expanded}
                title={expanded ? "Show panels" : "Expand radar"}
              >
                {expanded ? <Minimize2 /> : <Maximize2 />}
              </button>
            )}
            {!searchStrip && toolSearch}
            <div className="rd-actions" role="group" aria-label="Radar actions">
              <Voice command={props.command} />
              <button
                className="rd-palettes"
                title="Radar palettes"
                aria-label="Radar palettes"
                onClick={() => props.command("filter", 0)}
              >
                <SwatchBook />
              </button>
              <ThemeButton className="rd-theme" />
              <button
                className="rd-edit"
                aria-label="Edit layout"
                aria-keyshortcuts="E"
                title="Edit layout (E)"
                onClick={startEdit}
              >
                <Pencil />
              </button>
            </div>
          </>
        ) : (
          <>
            <b className="rd-draft">Draft</b>
            <ScanSummary store={props.store} />
            <button title="Undo layout change" disabled={!history.canUndo} onClick={history.undo}>
              <Undo2 />
            </button>
            <button title="Redo layout change" disabled={!history.canRedo} onClick={history.redo}>
              <Redo2 />
            </button>
            <label className="rd-realtime">
              <input type="checkbox" checked={realtime} onChange={(e) => setRealtime(e.target.checked)} />
              Live resize
            </label>
            <span className="rd-space" />
            {expanded ? (
              <button title="Restore panels" onClick={toggleMap}>
                <Minimize2 /> Restore
              </button>
            ) : (
              !rail && (
                <button className="rd-add" onClick={() => openPicker()}>
                  <Plus /> Panels
                </button>
              )
            )}
            <button className="rd-cancel" onClick={() => finish(false)}>
              Cancel
            </button>
            <button className="rd-done rd-finish" onClick={() => finish(true)}>
              <Check />
              Save &amp; finish
            </button>
          </>
        )}
      </header>
      {search && (
        <ToolPicker desk={props} close={() => setSearch(undefined)} productsOnly={search === "products"} />
      )}
      {leaving && (
        <dialog
          className="rd-search"
          ref={(el) => {
            if (el && !el.open) el.showModal();
          }}
          onCancel={() => setLeaving(undefined)}
        >
          <div className="rd-manage">
            <strong>Save your layout before leaving?</strong>
            <button
              onClick={() => {
                finish(true);
                requestAnimationFrame(leaving);
              }}
            >
              Save &amp; leave
            </button>
            <button
              onClick={() => {
                finish(false, true);
                requestAnimationFrame(leaving);
              }}
            >
              Discard &amp; leave
            </button>
            <button onClick={() => setLeaving(undefined)}>Keep editing</button>
          </div>
        </dialog>
      )}
      {editing && rail && (
        <Inspector
          key={picker.key}
          target={picker.id}
          desk={props}
          model={model}
          layout={layout}
          current={current}
          reset={() => replace(factory(current), true)}
          onStack={(left) => replace(collectPanels(model, left, current?.id))}
          leave={leave}
          pins={draftPins ?? props.store.read().details?.pins ?? []}
          commit={setDraftPins}
          collapse={() => setRail(false)}
        />
      )}
      <CameraGrip
        panels={props.canvasPanels}
        model={model}
        overTimeline={props.nationalView && !nationalPlayback}
        canDock={!stacked && focusedId !== "dock-Map"}
      />
      {inUse && (!expanded || focusedId === "dock-Map") && (
        <MapActions
          desk={props}
          expand={toggleMap}
          expanded={expanded}
          showScale={expanded || !(scale instanceof TabNode && scale.isSelected())}
          products={() => setSearch("products")}
        />
      )}
      {!inUse && !nationalProducts && (
        <div className="rn-slot" ref={props.nationalSlot} data-national={props.nationalView || undefined} />
      )}
      <div
        className="rd-layout"
        ref={dockHost}
        style={
          !stacked && minimum
            ? ({
                "--rd-width": minimum.width + "px",
                "--rd-height": minimum.height + "px",
              } as React.CSSProperties)
            : undefined
        }
        onDragStartCapture={(e) => {
          if (inUse) {
            e.preventDefault();
            e.stopPropagation();
            return;
          }
          if (!stacked && !e.defaultPrevented) document.body.classList.add("rr-dragging-tab");
        }}
        onDragEndCapture={() => document.body.classList.remove("rr-dragging-tab")}
        onDropCapture={() => document.body.classList.remove("rr-dragging-tab")}
      >
        <AlertSelection.Provider value={{ id: selectedAlert, select: selectAlert }}>
          <PlotSelection.Provider
            value={{
              plot,
              change: (key) => {
                choosePlot(key);
                const id = "dock-Charts";
                if (visible.getNodeById(id)) visible.doAction(Actions.selectTab(id));
                else props.route("charts");
              },
            }}
          >
            <Editing.Provider value={!inUse && !stacked}>
              <Layout
                ref={layout}
                model={visible}
                realtimeResize={realtime}
                onAction={(action) => {
                  if (
                    (inUse || stacked) &&
                    action.type !== Actions.SELECT_TAB &&
                    action.type !== Actions.SET_ACTIVE_TABSET
                  )
                    return;
                  if (action.type === Actions.MOVE_NODE && action.data.fromNode === "dock-Map") {
                    // Move the whole tabset so the map keeps its minimum size and drop rules.
                    const owner = visible.getNodeById("dock-Map")!.getParent()!;
                    const side = DockLocation.values.get(action.data.location);
                    if (!side || side === DockLocation.CENTER || action.data.toNode === owner.getId()) return;
                    return Actions.moveNode(owner.getId(), action.data.toNode, side, -1, true);
                  }
                  return sizeMapSplit(visible, action);
                }}
                onModelChange={(model) => model.setOnCreateTabSet(() => ({}))}
                factory={(node) => content(node.getComponent())}
                tabDragSpeed={0.08}
                supportsPopout={false}
                constrainFloatPanels
                onRenderTabSet={(set, values) => {
                  if (inUse) {
                    if (set === searchStrip) values.buttons.push(toolSearch);
                    return;
                  }
                  if (expanded) return;
                  const id = set.getSelectedNode()?.getId();
                  if (!id) return;
                  const selected = set.getSelectedNode()!;
                  if (set instanceof TabSetNode) {
                    values.stickyButtons.push(
                      <button
                        key="add"
                        className="rd-float rd-plus"
                        title={"Add tab beside " + selected.getName()}
                        onClick={() => openPicker(set.getId())}
                      >
                        <Plus />
                      </button>,
                    );
                  }
                  if (id === "dock-Map") return;
                  const destinations = [...panels, ...names]
                    .filter((name) => visible.getNodeById("dock-" + name)?.getParent() instanceof TabSetNode)
                    .filter(
                      (name) => name !== "Map" && visible.getNodeById("dock-" + name)?.getParent() !== set,
                    );
                  const floating = set.getLayoutId() !== visible.getRootRow()!.getLayoutId();
                  const canvasTab = id.startsWith("canvas:");
                  if (!canvasTab && !floating && set instanceof TabSetNode && !selected.isPinned())
                    values.buttons.push(
                      <button
                        key="float"
                        className="rd-float"
                        title={"Float " + set.getSelectedNode()?.getName()}
                        onClick={() => visible.doAction(Actions.popoutTab(id, "float"))}
                      >
                        <PanelsTopLeft />
                      </button>,
                    );
                  values.buttons.push(
                    <label key="move" className="rd-move" title="Move selected tab">
                      <ChevronDown />
                      <select
                        value=""
                        aria-label={"Move " + set.getSelectedNode()?.getName()}
                        onChange={(e) => {
                          const destination = e.target.value;
                          if (destination === "pin") {
                            visible.doAction(Actions.setTabPinned(id, !selected.isPinned()));
                            return;
                          }
                          if (destination.startsWith("drawer-")) {
                            visible.doAction(
                              Actions.moveNode(
                                id,
                                "border_" + destination.slice(7),
                                DockLocation.CENTER,
                                -1,
                                false,
                              ),
                            );
                            return;
                          }
                          const parent = visible
                            .getNodeById(
                              "dock-" + (destination.startsWith("with-") ? destination.slice(5) : "Map"),
                            )
                            ?.getParent();
                          if (parent)
                            visible.doAction(
                              Actions.moveNode(
                                id,
                                parent.getId(),
                                DockLocation.values.get(destination) ?? DockLocation.CENTER,
                                -1,
                                true,
                              ),
                            );
                        }}
                      >
                        <option value="" disabled>
                          Move tab
                        </option>
                        {!canvasTab && set instanceof TabSetNode && (
                          <option value="pin">{selected.isPinned() ? "Unpin tab" : "Pin tab"}</option>
                        )}
                        <optgroup label="Move to" disabled={selected.isPinned()}>
                          {["left", "right", "top", "bottom"].map((side) => (
                            <option key={side} value={side}>
                              Dock {side}
                            </option>
                          ))}
                          {!canvasTab && (
                            <>
                              {" "}
                              <option value="drawer-left">Left drawer</option>
                              <option value="drawer-right">Right drawer</option>
                              <option value="drawer-bottom">Bottom drawer</option>
                            </>
                          )}
                          {destinations.map((name) => (
                            <option key={name} value={"with-" + name}>
                              Group with {name}
                            </option>
                          ))}
                        </optgroup>
                      </select>
                    </label>,
                  );
                }}
                onRenderTab={(node, render) => {
                  render.content = panelLabel(node.getName(), props.nationalView);
                  if (!inUse && !stacked)
                    render.leading = node.isPinned() ? <Pin size={14} /> : <GripVertical size={14} />;
                }}
              />
            </Editing.Provider>
          </PlotSelection.Provider>
        </AlertSelection.Provider>
      </div>
    </section>,
    document.body,
  );
}
