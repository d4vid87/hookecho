import { useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { GripVertical } from "lucide-react";
import { Actions, DockLocation, Model, Orientation, RowNode, TabNode, TabSetNode } from "flexlayout-react";

type Box = { x: number; y: number; width: number; height: number };
type Point = Pick<Box, "x" | "y">;
const unit = (v: number) => Math.max(0, Math.min(1, v));
const gripWidth = 32;
const gap = 4;
const prefix = "canvas:";
const panelId = (name: string) => prefix + name;

// Stay in the original canvas and coordinate system. Only the map and visible
// panel rectangles can receive canvas input, even when other tabs lie between.
export class CanvasPanels {
  names: string[] = [];
  viewport?: Box;
  private map?: Box;
  private camera?: Point;
  private travel?: Box;
  private handle?: Box;
  private painted?: Box;
  private dockDetails = false;
  private overTimeline = false;
  grip: HTMLButtonElement | null = null;
  private seen = new Set<string>();
  private bounds = new Map<string, Box>();
  private ratio = 1;
  constructor(private repaint: () => void) {}
  begin(ratio: number) {
    this.ratio = ratio;
    this.seen.clear();
    this.handle = undefined;
  }
  positionCamera(point?: Point, dockDetails = this.dockDetails, overTimeline = this.overTimeline) {
    this.camera = point;
    this.dockDetails = dockDetails;
    this.overTimeline = overTimeline;
    this.repaint();
  }
  // Store fractions of available travel so that moving a splitter or changing
  // orientation keeps even a toolbar dragged to the far edge fully on the map.
  moveCamera(dx: number, dy: number, from = this.handle) {
    const r = this.travel;
    if (!r || !from) return;
    const point = {
      x: r.width ? unit((from.x + dx - r.x) / r.width) : 0.5,
      y: r.height ? unit((from.y + dy - r.y) / r.height) : 1,
    };
    this.positionCamera(point);
    return point;
  }
  get cameraHandle() {
    return this.handle;
  }
  private floatCamera(w: number, h: number, right: boolean, compact: boolean) {
    const map = this.map;
    if (!map || map.width < 65 || map.height < 50) return;
    const inset = 10;
    const offset = gripWidth + gap;
    const width = map.width - 2 * inset;
    // Leave room for the product readout, zoom stack and 2D/3D switch.
    const tall = map.height >= 330;
    const top = tall ? 72 : map.height >= 200 ? 58 : inset;
    const bottom =
      this.overTimeline && map.height >= 300
        ? 162
        : map.height >= 200 && (!tall || map.width < 550)
          ? 64
          : 18;
    const side = !tall || map.width < 440 ? 0 : bottom >= 64 ? 54 : 100;
    const height = map.height - top - bottom;
    const scale = Math.min(this.ratio, (width - offset - side) / w, height / h, compact ? 48 / h : Infinity);
    const size = offset + w * scale;
    const travel = {
      x: map.x + inset,
      y: map.y + top,
      width: Math.max(0, width - size - side),
      height: Math.max(0, height - h * scale),
    };
    this.travel = travel;
    const x = this.camera
      ? this.camera.x * travel.width
      : compact
        ? Math.min(travel.width, (width - size) / 2)
        : right
          ? travel.width
          : 0;
    const y = (this.camera?.y ?? 1) * travel.height;
    const left = travel.x + x;
    const at = travel.y + y;
    this.handle = { x: left, y: at, width: gripWidth, height: Math.min(48, h * scale) };
    return { x: (left + offset) / this.ratio, y: at / this.ratio, scale: scale / this.ratio };
  }
  place(name: string, w: number, h: number, x: number) {
    // Embedded plots use a region supplied by the Charts tab, not a new tab.
    if (name.startsWith("plot:")) {
      const r = this.bounds.get(name);
      if (!r || r.x < 0) return;
      return {
        x: r.x / this.ratio,
        y: r.y / this.ratio,
        width: r.width / this.ratio,
        height: r.height / this.ratio,
        scale: 1,
      };
    }
    if (
      !(name.endsWith(" panel") || name.endsWith(" drawer") || name === "Charts" || name === "3D controls") ||
      w <= 0 ||
      h <= 0
    )
      return;
    // The single row in perspective.rs is 56 points high. Only an explicit
    // preference can turn an expanded profile or camera into a split pane.
    if (name === "3D controls" && (h <= 64 || !this.dockDetails)) {
      return this.floatCamera(w, h, x * this.ratio > (this.map?.x ?? 0) + 24, h <= 64);
    }
    this.seen.add(name);
    const rect = this.bounds.get(name);
    if (!rect) return;
    const scale = Math.min(rect.width / w, rect.height / h, this.ratio * 1.5) / this.ratio;
    return {
      x: rect.x / this.ratio,
      y: rect.y / this.ratio,
      scale,
      width: rect.width / this.ratio,
      height: rect.height / this.ratio,
    };
  }
  finish() {
    // Move the handle with the actual canvas layer, without rendering the
    // entire React workspace during dragging or radar animation.
    if (this.grip) {
      const r = this.handle;
      if (this.grip.hidden !== !r) this.grip.hidden = !r;
      if (r && (r.x !== this.painted?.x || r.y !== this.painted.y || r.height !== this.painted.height)) {
        this.grip.style.transform = `translate(${r.x}px,${r.y}px)`;
        this.grip.style.height = r.height + "px";
        // Egui measures widgets before applying their layer transform. Give
        // the hit-test pass the new bounds even when replay is paused.
        queueMicrotask(this.repaint);
      }
      this.painted = r;
    }
    if (this.names.length === this.seen.size && this.names.every((n) => this.seen.has(n))) return false;
    this.names = Array.from(this.seen);
    return true;
  }
  reset() {
    this.painted = undefined;
    this.viewport = undefined;
    this.map = undefined;
    this.bounds.clear();
  }
  measure(slot: HTMLElement, viewport: Element, canvas: HTMLElement, controls: HTMLElement) {
    const map = slot.getBoundingClientRect();
    const hasMap = map.width > 0 && map.height > 0;
    this.reset();
    const regions = hasMap ? [map] : [];
    // Preserve plot coordinates for egui, but only expose the visible part of
    // each plot to hit testing when Charts scrolls inside its own tab.
    const clips = new Map<DOMRect, DOMRect>();
    for (const el of viewport.querySelectorAll<HTMLElement>(".rd-region")) {
      const box = el.getBoundingClientRect();
      const name = el.dataset.panel!;
      if (box.width && box.height && getComputedStyle(el).visibility === "visible") {
        regions.push(box);
        const scroller = el.closest(".flexlayout__tab_moveable, .flexlayout__tab");
        if (scroller) clips.set(box, scroller.getBoundingClientRect());
        this.bounds.set(name, box);
      } else {
        this.bounds.set(name, { x: -10000, y: -10000, width: 400, height: 600 });
      }
    }
    if (!regions.length) return;
    const x = Math.round(Math.min(...regions.map((r) => r.x)));
    const y = Math.round(Math.min(...regions.map((r) => r.y)));
    const relative = (r: Box) => ({ x: r.x - x, y: r.y - y, width: r.width, height: r.height });
    if (hasMap && regions.length > 1) this.viewport = relative(map);
    for (const [name, rect] of this.bounds) this.bounds.set(name, relative(rect));
    const clip = viewport.getBoundingClientRect();
    const left = Math.max(map.left, clip.left);
    const top = Math.max(map.top, clip.top);
    if (hasMap)
      this.map = {
        x: left - x,
        y: top - y,
        width: Math.min(map.right, clip.right) - left,
        height: Math.min(map.bottom, clip.bottom) - top,
      };
    document.body.style.setProperty("--rd-map-width", map.width + "px");
    document.body.style.setProperty("--rd-map-height", map.height + "px");
    const paths = regions.map((r) => {
      const inner = clips.get(r) ?? clip;
      const top = Math.max(r.top, clip.top, inner.top) - y,
        left = Math.max(r.left, clip.left, inner.left) - x,
        right = Math.min(r.right, clip.right, inner.right) - x,
        bottom = Math.min(r.bottom, clip.bottom, inner.bottom) - y;
      if (left >= right || top >= bottom) return "";
      return "M" + left + " " + top + "H" + right + "V" + bottom + "H" + left + "Z";
    });
    const box = {
      left: x + "px",
      top: y + "px",
      width: Math.round(Math.max(...regions.map((r) => r.right)) - x) + "px",
      height: Math.round(Math.max(...regions.map((r) => r.bottom)) - y) + "px",
      clipPath:
        hasMap && regions.length === 1 &&
        regions[0].y >= clip.top &&
        map.left >= clip.left &&
        map.right <= clip.right &&
        map.bottom <= clip.bottom
          ? ""
          : paths.some(Boolean)
            ? 'path("' + paths.join(" ") + '")'
            : "inset(100%)",
    };
    Object.assign(canvas.style, box);
    Object.assign(controls.style, box);
    document.body.style.setProperty("--rd-map-left", map.left + "px");
    document.body.style.setProperty("--rd-map-top", map.top + "px");
    this.repaint();
  }
}

export function cameraConfig(config: { camera?: Point; dockDetails?: boolean } | undefined) {
  const p = config?.camera;
  return {
    ...(p && Number.isFinite(p.x) && Number.isFinite(p.y) ? { camera: { x: unit(p.x), y: unit(p.y) } } : {}),
    ...(config?.dockDetails === true ? { dockDetails: true } : {}),
  };
}

// The existing egui layer owns the buttons, sliders and charts. Only its grip
// is HTML. Use the same clipped origin as the canvas, including in the editor.
export function CameraGrip({
  panels,
  model,
  overTimeline,
  canDock,
}: {
  panels: CanvasPanels;
  model: Model;
  overTimeline: boolean;
  canDock: boolean;
}) {
  const grip = useRef<HTMLButtonElement>(null);
  const drag = useRef<{ id: number; x: number; y: number; from: Box; moved?: Point } | null>(null);
  const node = model.getNodeById("dock-Map") as TabNode;
  const saved = node.getConfig()?.camera as Point | undefined;
  // A maximized map or a temporary stacked layout has no visible side slot.
  // Keep the user's preference for when the normal workspace returns.
  const dock = canDock && node.getConfig()?.dockDetails === true;
  useLayoutEffect(() => {
    panels.grip = grip.current;
    panels.positionCamera(saved, dock, overTimeline);
    return () => {
      panels.grip = null;
      drag.current = null;
    };
  }, [panels, model, saved, dock, overTimeline]);
  const commit = (camera?: Point) => {
    panels.positionCamera(camera);
    model.doAction(Actions.updateNodeAttributes(node.getId(), { config: { ...node.getConfig(), camera } }));
  };
  return createPortal(
    <button
      hidden
      ref={grip}
      className="rd-camera-grip"
      style={{ width: gripWidth }}
      aria-label="Move 3D controls"
      title="Drag or use arrow keys to move 3D controls. Double-click or press Home to reset."
      onPointerDown={(e) => {
        const from = panels.cameraHandle;
        if (!from || !e.isPrimary || e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY, from };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d || e.pointerId !== d.id) return;
        const dx = e.clientX - d.x,
          dy = e.clientY - d.y;
        if (d.moved || Math.hypot(dx, dy) > 3) d.moved = panels.moveCamera(dx, dy, d.from);
      }}
      onPointerUp={(e) => {
        const d = drag.current;
        if (!d || e.pointerId !== d.id) return;
        drag.current = null;
        if (d.moved) commit(d.moved);
      }}
      onLostPointerCapture={(e) => {
        if (drag.current?.id !== e.pointerId) return;
        drag.current = null;
        panels.positionCamera(saved);
      }}
      onDoubleClick={() => commit()}
      onKeyDown={(e) => {
        const step = e.shiftKey ? 40 : 8;
        const dx = e.key === "ArrowRight" ? step : e.key === "ArrowLeft" ? -step : 0;
        const dy = e.key === "ArrowDown" ? step : e.key === "ArrowUp" ? -step : 0;
        if (dx || dy) commit(panels.moveCamera(dx, dy));
        else if (e.key === "Home" || e.key === "Enter" || e.key === " ") commit();
        else return;
        e.preventDefault();
        e.stopPropagation();
      }}
    >
      <GripVertical size={19} />
    </button>,
    document.getElementById("radar-desktop")!,
  );
}

// Closing a temporary split should give its share back to its neighbor.
// FlexLayout otherwise distributes it across the entire row on every reopen.
function removePanel(model: Model, id: string) {
  const set = model.getNodeById(id)?.getParent();
  const items = set?.getParent()?.getChildren() ?? [];
  if (set instanceof TabSetNode && set.getChildren().length === 1 && items.length > 1) {
    const i = items.indexOf(set);
    const before = items[i - 1],
      after = items[i + 1];
    const map = model.getNodeById("dock-Map")?.getParent();
    const neighbor = after === map ? after : (before ?? after);
    if (neighbor instanceof TabSetNode || neighbor instanceof RowNode) {
      model.doAction(
        Actions.group([
          Actions.updateNodeAttributes(neighbor.getId(), { weight: set.getWeight() + neighbor.getWeight() }),
          Actions.deleteTab(id),
        ]),
      );
      return;
    }
  }
  model.doAction(Actions.deleteTab(id));
}

// Transient tabs follow the lifetime of the underlying tool. Keep their
// destinations separate so restoring a layout cannot reopen a closed drawer.
export function useCanvasTabs(
  model: Model,
  names: string[],
  slot: string,
  compact: boolean,
  editing: boolean,
) {
  // The desktop map's usual 610px minimum would push a new panel
  // offscreen beside a station column. Share the available space while
  // tools are open, then restore the exact map limits for the template.
  // Closed panels should reopen in the same place during a draft. Write those
  // positions only when the user saves, and drop them on cancel or model change.
  const positions = useRef(new Map<string, string>());
  useLayoutEffect(() => {
    positions.current.clear();
  }, [model, slot]);
  const open = names.length > 0;
  useLayoutEffect(() => {
    if (!open) return;
    const map = model.getNodeById("dock-Map")!.getParent() as TabSetNode;
    const original = { minWidth: map.getAttrMinWidth(), minHeight: map.getAttrMinHeight() };
    const limits = {
      minWidth: Math.min(original.minWidth, 240),
      minHeight: Math.min(original.minHeight, 160),
    };
    if (limits.minWidth === original.minWidth && limits.minHeight === original.minHeight) return;
    model.doAction(Actions.updateNodeAttributes(map.getId(), limits));
    return () => {
      if (model.getNodeById(map.getId()) === map)
        model.doAction(Actions.updateNodeAttributes(map.getId(), original));
    };
  }, [model, open]);
  useLayoutEffect(() => {
    const active = new Set(names.map(panelId));
    const stale: string[] = [];
    model.visitNodes((n) => {
      if (n instanceof TabNode && n.getId().startsWith(prefix) && !active.has(n.getId()))
        stale.push(n.getId());
    });
    for (const id of stale) removePanel(model, id);
    for (const name of names) {
      const id = panelId(name);
      if (model.getNodeById(id)) continue;
      let side = compact ? DockLocation.BOTTOM : DockLocation.RIGHT;
      let weight = compact ? 46 : 37;
      let neighbor = "";
      try {
        const saved = JSON.parse(
          positions.current.get(name) ?? localStorage.getItem(slot + ":panel:" + name) ?? "null",
        );
        side = DockLocation.values.get(saved?.side) ?? side;
        if (Number.isFinite(saved?.weight)) weight = Math.min(90, Math.max(10, saved.weight));
        if (typeof saved?.neighbor === "string") neighbor = saved.neighbor;
      } catch {}
      const map = model.getNodeById("dock-Map")!.getParent() as TabSetNode;
      const parent = model.getNodeById(neighbor)?.getParent();
      const target =
        parent instanceof TabSetNode && parent.getLayoutId() === map.getLayoutId() ? parent : map;
      if (target === map && side === DockLocation.CENTER)
        side = compact ? DockLocation.BOTTOM : DockLocation.RIGHT;
      const total = target.getParent()?.getOrientation() === side.getOrientation() ? target.getWeight() : 100;
      model.doAction(
        Actions.addTab(
          { type: "tab", id, name, component: id, enableClose: false, enablePin: false },
          target.getId(),
          side,
          -1,
          true,
        ),
      );
      if (side !== DockLocation.CENTER) {
        const set = model.getNodeById(id)!.getParent()!;
        model.doAction(
          Actions.group([
            Actions.updateNodeAttributes(set.getId(), {
              weight: (total * weight) / 100,
              // Keep the search box AND storm choices reachable when there are
              // already splits above and below the map on a phone.
              ...(compact && side.getOrientation() === Orientation.VERT && name === "Replay panel"
                ? { minHeight: Math.min(340, Math.max(240, innerHeight * 0.4)) }
                : {}),
            }),
            Actions.updateNodeAttributes(target.getId(), { weight: (total * (100 - weight)) / 100 }),
          ]),
        );
      }
    }
    function save(action?: Parameters<Model["doAction"]>[0]) {
      if (
        action &&
        (action.isAdjusting() ||
          ![Actions.MOVE_NODE, Actions.ADJUST_WEIGHTS, Actions.GROUP].includes(action.type))
      )
        return;
      for (const name of names) {
        const node = model.getNodeById(panelId(name));
        const set = node?.getParent();
        if (!(set instanceof TabSetNode)) continue;
        const row = set.getParent()!;
        const items = row.getChildren() as TabSetNode[];
        const peer = set.getChildren().find((n) => n !== node);
        const i = items.indexOf(set);
        const after = i > 0 && items[i + 1] !== model.getNodeById("dock-Map")?.getParent();
        const next = items[i + (after ? -1 : 1)];
        const vertical = row.getOrientation() === Orientation.VERT;
        const side = peer ? "center" : vertical ? (after ? "bottom" : "top") : after ? "right" : "left";
        const neighbor =
          peer?.getId() ?? (next instanceof TabSetNode ? next.getSelectedNode()?.getId() : undefined);
        const weight = (100 * set.getWeight()) / (set.getWeight() + (next?.getWeight() ?? 100));
        positions.current.set(name, JSON.stringify({ side, weight, neighbor }));
      }
      if (!editing) {
        for (const [name, data] of positions.current) {
          try {
            localStorage.setItem(slot + ":panel:" + name, data);
          } catch {}
        }
        positions.current.clear();
      }
    }
    save();
    model.addChangeListener(save);
    return () => model.removeChangeListener(save);
  }, [model, names, slot, compact, editing]);
}

export function persistentModel(model: Model) {
  const json = model.toJson();
  const remove: string[] = [];
  model.visitNodes((n) => {
    if (n instanceof TabNode && n.getId().startsWith(prefix)) remove.push(n.getId());
  });
  if (!remove.length) return json;
  const copy = Model.fromJson(json);
  for (const id of remove) removePanel(copy, id);
  return copy.toJson();
}
