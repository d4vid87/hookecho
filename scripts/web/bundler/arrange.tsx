import { useLayoutEffect, useRef, useState, type PointerEvent } from "react";
import {
  GripVertical,
  Move,
  Minus,
  Plus,
  Undo2,
  Redo2,
  RotateCcw,
  Check,
  Magnet,
  Ungroup,
  Group,
  ChevronDown,
  Pencil,
  Eye,
  EyeOff,
  Lock,
  Unlock,
  Copy,
  Contrast,
  PanelLeft,
  PanelRight,
  PanelTop,
  PanelBottom,
  ChevronsUp,
  ChevronsDown,
} from "lucide-react";

import { ThemeButton } from "./themes";

type Box = { x: number; y: number; w: number; h: number };
type Position = {
  x: number;
  y: number;
  scale: number;
  sy?: number;
  locked?: boolean;
  hidden?: boolean;
  dim?: boolean;
  drawer?: boolean;
};
const protectedControl = (name: string) => ["Warnings", "Customize", "Fold toolbar"].includes(name);
const isLayer = (name: string) =>
  name.endsWith(" panel") ||
  ["Color scale", "Charts", "Zoom & pin", "2D / 3D", "3D controls", "Warnings"].includes(name);
export const copySuffix = " · copy";
export function editKey(e: KeyboardEvent) {
  return (
    e.key.toLowerCase() === "e" &&
    !e.repeat &&
    !e.ctrlKey &&
    !e.metaKey &&
    !e.altKey &&
    !e.shiftKey &&
    !document.querySelector("dialog[open]") &&
    !(
      e.target instanceof HTMLElement &&
      (e.target.isContentEditable || e.target.closest("input,select,textarea,[role=textbox]"))
    )
  );
}

type Layout = Record<string, Position>;
type Drag = {
  id: number;
  x: number;
  y: number;
  corner: string;
  before: Layout;
  rect: Box;
  base: Box;
  name: string;
};
const groups: Record<string, string[]> = {
  "Zoom & pin": ["Zoom in", "Zoom out", "Pin a reading"],
  "2D / 3D": ["2D", "3D"],
  Station: ["Site", "Scan time", "Loop status", "Product", "Source", "Tilt", "Filter"],
  Playback: [
    "Station previous scan",
    "Play / pause",
    "Station next scan",
    "Playback time",
    "Scrubber",
    "Loop speed",
    "Restart radar loop",
  ],
};
const parentOf = new Map(
  Object.entries(groups).flatMap(([parent, children]) => children.map((name) => [name, parent] as const)),
);
const clamp = (v: number, end: number) => Math.min(Math.max(0, v), Math.max(0, end));
const keyPrefix = "hookecho-arrange-v1:";
function read(key: string): Layout {
  const result: Layout = {};
  try {
    const saved = JSON.parse(localStorage.getItem(key) || "{}");
    for (const [id, entry] of Object.entries(saved)) {
      if (!entry || typeof entry !== "object") continue;
      const { x, y, scale, sy, locked, hidden, dim, drawer } = entry as Position;
      if (
        id.length <= 100 &&
        !Object.hasOwn(Object.prototype, id) &&
        [x, y, scale].every(Number.isFinite) &&
        x >= 0 &&
        x <= 1 &&
        y >= 0 &&
        y <= 1 &&
        scale >= 0.25 &&
        scale <= 3
      )
        result[id] = {
          x,
          y,
          scale,
          sy: sy && Number.isFinite(sy) && sy >= 0.25 && sy <= 3 && !isLayer(id) ? sy : undefined,
          locked: locked === true,
          hidden: !protectedControl(id) && hidden === true,
          dim: !isLayer(id) && dim === true,
          drawer: !protectedControl(id) && drawer === true,
        };
    }
  } catch {
    /* A browser with storage disabled can still preview a layout. */
  }
  return result;
}

function snap(start: number, size: number, limit: number, others: [number, number][]) {
  const candidates = [
    0,
    10,
    limit / 2,
    limit - 10,
    limit,
    ...others.flatMap(([a, w]) => [a - 6, a, a + w / 2, a + w, a + w + 6]),
  ];
  // Equal space between two neighbors or the same gutter beyond either.
  const sorted = others.slice().sort(([a], [b]) => a - b);
  for (let i = 1; i < sorted.length; i++) {
    const [a, wa] = sorted[i - 1],
      [b, wb] = sorted[i],
      gap = b - a - wa;
    if (gap > 0) candidates.push(b + wb + gap + size / 2, a - gap - size / 2);
    if (gap > size) candidates.push((a + wa + b) / 2);
  }
  let best = 6,
    delta = 0,
    guide: number | undefined;
  for (const p of [start, start + size / 2, start + size])
    for (const c of candidates) {
      if (Math.abs(c - p) < best && start + c - p >= 0 && start + size + c - p <= limit) {
        delta = c - p;
        best = Math.abs(delta);
        guide = c;
      }
    }
  return { at: start + delta, guide };
}

// Egui reports natural bounds in logical points. Saved anchors use the available
// travel after resizing, so edge-aligned controls stay attached on other screens.
export class Arrangement {
  private key = "";
  private incoming = new Map<string, Box>();
  private html = new Map<string, Box>();
  // React-only panels report untransformed bounds when their size changes.
  // They share the same position history and logical coordinates as the canvas.
  measure(name: string, box?: Box) {
    const prev = this.html.get(name);
    if (!box) this.html.delete(name);
    else if (prev && prev.x === box.x && prev.y === box.y && prev.w === box.w && prev.h === box.h) return;
    else this.html.set(name, box);
    this.repaint();
  }
  private live = false;
  private saved: Layout = {};
  private history: Layout[] = [];
  private cursor = 0;
  private changed = false;
  private drag?: Drag;
  private folded = new Set<string>();
  edge = "";
  width = 0;
  height = 0;
  ratio = 1;
  boxes = new Map<string, Box>();
  editing = false;
  picked = "Logo";
  detail = false;
  magnetic = true;
  message = "";
  guides: (number | undefined)[] = [];
  constructor(
    private render: () => void,
    private repaint: () => void,
    private focus: () => void,
  ) {}
  get current() {
    return this.history[this.cursor] ?? this.saved;
  }
  get canUndo() {
    return this.cursor > 0;
  }
  get canRedo() {
    return this.cursor < this.history.length - 1;
  }
  get active() {
    return this.boxes.has(this.picked) ? this.picked : (this.boxes.keys().next().value ?? "");
  }
  get dragging() {
    return !!this.drag;
  }
  frame(profile: string, width: number, height: number, ratio: number) {
    if (width < 820 || height < 400 || !Number.isFinite(ratio) || ratio <= 0) return false;
    const key = keyPrefix + profile;
    if (this.key !== key) {
      this.drag = undefined;
      this.edge = "";
      this.guides = [];
      this.key = key;
      this.folded.clear();
      this.saved = read(key);
      this.history = [];
      this.cursor = 0;
      this.editing = false;
      this.changed = true;
    }
    if (this.width !== width || this.height !== height || this.ratio !== ratio) {
      this.changed = true;
      this.width = width;
      this.height = height;
      this.ratio = ratio;
    }
    this.live = true;
    return true;
  }
  place(name: string, x: number, y: number, w: number, h: number) {
    if (!this.live || !(w > 0 && h > 0)) return;
    const last = this.boxes.get(name);
    const r = last && last.x === x && last.y === y && last.w === w && last.h === h ? last : { x, y, w, h };
    this.incoming.set(name, r);
    if (!this.current[name]) return;
    const box = this.rect(name, r);
    if (this.concealed(name)) return { x: -10000, y: -10000, scale: 1 };
    return {
      x: box.x,
      y: box.y,
      scale: Math.min(box.w / w, box.h / h),
      width: box.w,
      height: box.h,
      opacity: this.current[name].dim ? 0.66 : 1,
    };
  }
  concealed(name: string): boolean {
    const parent = parentOf.get(name);
    return (
      !this.editing &&
      (!!this.current[name]?.hidden || this.folded.has(name) || !!(parent && this.concealed(parent)))
    );
  }
  fold(name: string) {
    if (!this.folded.delete(name)) this.folded.add(name);
    this.update();
  }
  isFolded(name: string) {
    return this.folded.has(name);
  }
  change(patch: Partial<Position>) {
    const name = this.active,
      b = this.boxes.get(name);
    if (!b || this.drag) return;
    this.commit({ ...this.current, [name]: { ...(this.current[name] ?? this.stored(b, 1)), ...patch } });
  }
  duplicate() {
    const source = this.active;
    const name = source + copySuffix;
    const r = this.rect(source);
    const below = r.y + r.h + 10;
    const y = below + r.h <= this.height ? below : r.y - r.h - 10;
    this.boxes.set(name, this.boxes.get(this.active)!);
    this.picked = name;
    this.commit({
      ...this.current,
      [name]: {
        ...this.current[source],
        hidden: false,
        locked: false,
        drawer: false,
        ...this.stored({ ...r, y }, r.w / this.boxes.get(name)!.w),
      },
    });
  }
  align(side: string, r = this.rect(this.active)) {
    const { width: w, height: h } = this;
    const margin = Math.min(8, Math.max(0, (w - r.w) / 2), Math.max(0, (h - r.h) / 2));
    const top = Math.min(
      h - r.h,
      Math.max(
        ...["Station", "Customize", "Radar", "Logo", "National controls"].map((id) => {
          const b = this.boxes.get(id);
          return b ? b.y + b.h : 0;
        }),
      ) + margin,
    );
    return {
      ...r,
      x: side === "left" ? margin : side === "right" ? w - r.w - margin : clamp(r.x, w - r.w),
      y: side === "top" ? top : side === "bottom" ? h - r.h - margin : Math.max(top, clamp(r.y, h - r.h)),
    };
  }
  dock(side: string) {
    const r = this.align(side);
    this.change(this.stored(r, r.w / this.boxes.get(this.active)!.w));
  }
  finish(visible: boolean) {
    if (!this.live || !visible) this.incoming.clear();
    else for (const [id, b] of this.html) this.incoming.set(id, b);
    this.live = false;
    for (const id of Object.keys(this.current)) {
      if (!id.endsWith(copySuffix)) continue;
      const original = this.incoming.get(id.slice(0, -copySuffix.length));
      if (original) this.incoming.set(id, original);
    }
    const next = this.incoming;
    this.incoming = this.boxes;
    this.boxes = next;
    let different = this.changed || next.size !== this.incoming.size;
    if (!different)
      for (const [name, r] of next) {
        const b = this.incoming.get(name);
        if (!b || b.x !== r.x || b.y !== r.y || b.w !== r.w || b.h !== r.h) {
          different = true;
          break;
        }
      }
    this.incoming.clear();
    this.changed = false;
    if (!next.size && this.editing) {
      this.editing = false;
      this.history = [];
      this.cursor = 0;
      this.drag = undefined;
      this.edge = "";
      this.guides = [];
      this.repaint();
      return true;
    }
    return different;
  }
  rect(name: string, r = this.boxes.get(name)!): Box {
    const pos = this.current[name];
    if (!pos) return r;
    const s = Math.min(pos.scale, this.width / r.w, pos.sy ? 3 : this.height / r.h);
    const w = r.w * s,
      h = pos.sy ? Math.min(this.height, r.h * pos.sy) : r.h * s;
    return { x: pos.x * (this.width - w), y: pos.y * (this.height - h), w, h };
  }
  // Keep each button's original flex slot. A moved button remains the same
  // focusable React node and Broadcast retains its user-activated link.
  style(name: string) {
    const b = this.boxes.get(name);
    if (!b || !this.current[name]) return;
    const r = this.rect(name, b);
    return {
      visibility: this.concealed(name) ? ("hidden" as const) : undefined,
      opacity: this.current[name].dim ? 0.66 : 1,
      transformOrigin: "center",
      transform: `translate(${r.x - b.x + (r.w - b.w) / 2}px,${r.y - b.y + (r.h - b.h) / 2}px) scale(${r.w / b.w},${r.h / b.h})`,
      zIndex: 3,
      boxShadow: "0 0 0 1px #45474a",
      backgroundColor: "#000",
    };
  }
  private update() {
    this.message = "";
    this.render();
    this.repaint();
  }
  start(name = this.boxes.has("Logo") ? "Logo" : "Radar") {
    if (!this.boxes.size) return;
    this.editing = true;
    this.picked = name;
    this.detail = parentOf.has(name);
    this.history = [this.saved];
    this.cursor = 0;
    this.guides = [];
    this.update();
  }
  close(save: boolean) {
    if (this.drag) this.end(save);
    if (save) {
      try {
        if (Object.keys(this.current).length) localStorage.setItem(this.key, JSON.stringify(this.current));
        else localStorage.removeItem(this.key);
      } catch {
        this.message = "Couldn’t save. Allow site storage or cancel.";
        this.render();
        return;
      }
      this.saved = this.current;
      for (const name of this.folded) if (!this.saved[name]?.drawer) this.folded.delete(name);
    }
    this.drag = undefined;
    this.edge = "";
    this.guides = [];
    this.editing = false;
    this.history = [];
    this.cursor = 0;
    this.detail = false;
    this.update();
    this.focus();
  }
  select(name: string) {
    this.picked = name;
    this.detail = parentOf.has(name);
    this.render();
  }
  commit(layout: Layout) {
    this.history = [...this.history.slice(Math.max(0, this.cursor - 79), this.cursor + 1), layout];
    this.cursor = this.history.length - 1;
    this.update();
  }
  jump(dir: number) {
    if (this.drag) this.end(false);
    this.cursor = clamp(this.cursor + dir, this.history.length - 1);
    this.update();
  }
  reset(all = false) {
    if (this.drag) this.end(false);
    const next = { ...this.current };
    delete next[this.active];
    if (groups[this.active]) for (const child of groups[this.active]) delete next[child];
    this.commit(all ? {} : next);
  }
  private fit(b: Box, scale: number) {
    return Math.min(Math.max(0.65, scale), 3, this.width / b.w, this.height / b.h);
  }
  private stored(r: Box, scale: number) {
    const x = this.width - r.w,
      y = this.height - r.h;
    return { x: x > 0 ? clamp(r.x, x) / x : 0, y: y > 0 ? clamp(r.y, y) / y : 0, scale };
  }
  adjust(dx: number, dy: number, by: number) {
    const name = this.active,
      b = this.boxes.get(name);
    if (!b || this.drag || this.current[name]?.locked) return;
    const r = this.rect(name, b),
      scale = by ? this.fit(b, Math.round((r.w / b.w + by) * 100) / 100) : r.w / b.w;
    const w = b.w * scale,
      h = Math.min(this.height, 3 * b.h, Math.max(0.65 * b.h, (r.h * scale * b.w) / r.w));
    const pos = this.stored({ x: r.x + dx + (r.w - w) / 2, y: r.y + dy + (r.h - h) / 2, w, h }, scale);
    this.change({ ...pos, sy: Math.abs(h / b.h - scale) > 0.001 ? h / b.h : undefined });
  }
  begin(e: PointerEvent<HTMLElement>, name: string, corner = "") {
    if ((e.type === "pointerdown" && e.button !== 0) || !e.isPrimary || this.drag) return;
    const base = this.boxes.get(name);
    if (!base) return;
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    if (!this.editing) this.start(name);
    this.picked = name;
    if (this.current[name]?.locked) {
      this.render();
      return;
    }
    this.drag = {
      name,
      base,
      id: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      corner,
      before: this.current,
      rect: this.rect(name, base),
    };
    this.render();
  }
  move(e: PointerEvent<HTMLElement>) {
    const d = this.drag;
    if (!d || e.pointerId !== d.id) return;
    const dx = (e.clientX - d.x) / this.ratio,
      dy = (e.clientY - d.y) / this.ratio;
    const { name, rect: r, base: b, corner } = d;
    if (Math.abs(dx) + Math.abs(dy) < 2 && this.current === d.before) return;
    let next = { ...r, x: r.x + dx, y: r.y + dy };
    this.guides = [];
    this.edge = "";
    const snapOn = this.magnetic && !e.altKey;
    const others = snapOn
      ? this.visible()
          .filter((id) => id !== name && !this.current[id]?.hidden)
          .map((id) => this.rect(id))
      : [];
    if (corner) {
      const west = corner.includes("w"),
        north = corner.includes("n");
      const horizontal = west || corner.includes("e"),
        vertical = north || corner.includes("s");
      const dw = horizontal ? (west ? -dx : dx) : 0,
        dh = vertical ? (north ? -dy : dy) : 0;
      const match = (size: number, key: "w" | "h") => {
        const near = others.find((rect) => Math.abs(rect[key] - size) < 5);
        if (near) this.guides[key === "w" ? 0 : 1] = near[key === "w" ? "x" : "y"] + near[key];
        return near?.[key] ?? size;
      };
      if ((horizontal && vertical) || isLayer(name) || e.shiftKey) {
        const fraction =
          horizontal && vertical
            ? (dw * r.w + dh * r.h) / (r.w * r.w + r.h * r.h)
            : horizontal
              ? dw / r.w
              : dh / r.h;
        // After a one-axis stretch, either side can hit its limit first.
        const requested = horizontal
          ? match(r.w * (1 + fraction), "w") / r.w
          : match(r.h * (1 + fraction), "h") / r.h;
        const factor = Math.min(
          this.width / r.w,
          this.height / r.h,
          (3 * b.w) / r.w,
          (3 * b.h) / r.h,
          Math.max((0.65 * b.w) / r.w, (0.65 * b.h) / r.h, requested),
        );
        next.w = r.w * factor;
        next.h = r.h * factor;
      } else {
        next.w = horizontal ? Math.min(this.width, 3 * b.w, Math.max(0.65 * b.w, match(r.w + dw, "w"))) : r.w;
        next.h = vertical ? Math.min(this.height, 3 * b.h, Math.max(0.65 * b.h, match(r.h + dh, "h"))) : r.h;
      }
      next.x = r.x + (west ? r.w - next.w : horizontal ? 0 : (r.w - next.w) / 2);
      next.y = r.y + (north ? r.h - next.h : vertical ? 0 : (r.h - next.h) / 2);
    } else if (snapOn) {
      const a = snap(
        next.x,
        r.w,
        this.width,
        others.map((t) => [t.x, t.w]),
      );
      const c = snap(
        next.y,
        r.h,
        this.height,
        others.map((t) => [t.y, t.h]),
      );
      next.x = a.at;
      next.y = c.at;
      this.guides = [a.guide, c.guide];
      const px = e.clientX / this.ratio,
        py = e.clientY / this.ratio;
      this.edge =
        px <= 14
          ? "left"
          : px >= this.width - 14
            ? "right"
            : py <= 14
              ? "top"
              : py >= this.height - 14
                ? "bottom"
                : "";
      if (this.edge) {
        next = this.align(this.edge, next);
        this.guides = [];
      }
    }
    const scale = next.w / b.w;
    this.history[this.cursor] = {
      ...d.before,
      [name]: {
        ...d.before[name],
        ...this.stored(next, scale),
        sy: Math.abs(next.h / b.h - scale) > 0.001 ? next.h / b.h : undefined,
      },
    };
    this.update();
  }
  end(keep: boolean, id?: number) {
    const d = this.drag;
    if (!d || (id !== undefined && d.id !== id)) return;
    this.drag = undefined;
    this.edge = "";
    this.guides = [];
    const layout = this.current;
    this.history[this.cursor] = d.before;
    if (keep && d.before !== layout) this.commit(layout);
    else this.update();
  }
  visible() {
    return Array.from(this.boxes.keys()).filter((name) => {
      if (name.endsWith(copySuffix) && !this.current[name]) return false;
      const parent = parentOf.get(name);
      if (parent) return this.detail || !!this.current[name] || !this.boxes.has(parent);
      return !this.detail || !groups[name];
    });
  }
  toggleDetail() {
    this.detail = !this.detail;
    this.picked = this.detail
      ? (groups[this.active]?.[0] ?? this.active)
      : (parentOf.get(this.active) ?? this.active);
    this.render();
  }
  toggleSnap() {
    this.magnetic = !this.magnetic;
    this.render();
  }
}

export function ArrangeOverlay({
  a,
  shortcuts,
  voice,
  flex,
}: {
  flex?: () => void;
  a: Arrangement;
  shortcuts: string[];
  voice?: React.ReactNode;
}) {
  const dock = useRef<HTMLDivElement>(null);
  const grip = useRef<{ x: number; y: number } | null>(null);
  const editing = a.editing;
  // Alt exposes drag targets without intercepting regular canvas clicks, wheel
  // zoom, or map gestures. Keep the captured node mounted as the editor opens.
  const [quick, setQuick] = useState(false);
  useLayoutEffect(() => {
    if (editing) {
      setQuick(false);
      return;
    }
    const show = (e: KeyboardEvent) => {
      if (editKey(e) && a.boxes.size) {
        e.preventDefault();
        e.stopPropagation();
        if (flex) flex();
        else a.start();
        return;
      }
      if (e.key === "Alt" && !e.repeat && !e.ctrlKey && !e.metaKey && a.boxes.size) setQuick(true);
    };
    const hide = () => setQuick(false);
    window.addEventListener("keydown", show, true);
    window.addEventListener("keyup", hide);
    window.addEventListener("blur", hide);
    return () => {
      window.removeEventListener("keydown", show, true);
      window.removeEventListener("keyup", hide);
      window.removeEventListener("blur", hide);
    };
  }, [editing, a, flex]);
  useLayoutEffect(() => {
    if (!editing) return;
    dock.current?.focus({ preventScroll: true });
    const key = (e: KeyboardEvent) => {
      if (!a.editing || (e.metaKey && e.key.toLowerCase() !== "z")) return;
      if (e.key === "Tab") {
        const items = Array.from(
          dock.current!.parentElement!.querySelectorAll<HTMLElement>("select,button:enabled"),
        );
        const i = items.indexOf(document.activeElement as HTMLElement);
        if (i === -1 || (i === 0 && e.shiftKey) || (i === items.length - 1 && !e.shiftKey)) {
          e.preventDefault();
          items[e.shiftKey ? items.length - 1 : 0].focus();
        }
      }
      e.stopPropagation();
      if (editKey(e)) {
        e.preventDefault();
        a.close(true);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        if (a.dragging) a.end(false);
        else a.close(false);
        return;
      }
      if (e.target instanceof HTMLSelectElement) return;
      const step = e.shiftKey ? 10 : 1;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") a.jump(e.shiftKey ? 1 : -1);
      else if (e.ctrlKey && e.key.toLowerCase() === "y") a.jump(1);
      else if (e.key === "ArrowLeft") a.adjust(-step, 0, 0);
      else if (e.key === "ArrowRight") a.adjust(step, 0, 0);
      else if (e.key === "ArrowUp") a.adjust(0, -step, 0);
      else if (e.key === "ArrowDown") a.adjust(0, step, 0);
      else if (e.key === "+" || e.key === "=") a.adjust(0, 0, 0.1);
      else if (e.key === "-") a.adjust(0, 0, -0.1);
      else if (e.key === "Delete" || e.key === "Backspace") a.reset();
      else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) a.close(true);
      else return;
      e.preventDefault();
    };
    const blur = () => {
      a.end(false);
      grip.current = null;
    };
    const resetDock = () => {
      if (dock.current)
        for (const prop of ["left", "top", "bottom", "transform"]) dock.current.style.removeProperty(prop);
      blur();
    };
    window.addEventListener("resize", resetDock);
    window.addEventListener("keydown", key, true);
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("resize", resetDock);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("blur", blur);
    };
  }, [editing, a]);
  const name = a.active;
  if (!name) return null;
  const z = a.ratio;
  const box = (id: string) => {
    const r = a.rect(id);
    return { left: r.x * z, top: r.y * z, width: r.w * z, height: r.h * z };
  };
  const size = Math.round((a.rect(name).w / a.boxes.get(name)!.w) * 100);
  const selected = box(name),
    pos = a.current[name];
  const copy = name.endsWith(copySuffix);
  const locked = !!pos?.locked;
  const barEnd = Math.max(
    ...["Logo", "Radar", "National", "Dual", "Quad", "Wipe", "Pinned reading"].map((id) => {
      const b = a.boxes.get(id);
      return b ? b.x + b.w : 0;
    }),
  );
  const freeEnd = Math.min(
    ...["Locate", "Live / archive", "Replay", "Warnings", "Fold toolbar"].map(
      (id) => a.boxes.get(id)?.x ?? a.width,
    ),
  );
  const gap = (freeEnd - barEnd) * z;
  // Allow for the optional sidebar toggle beside Locate.
  const voiceSpace = voice ? 39 : 0;
  const compact = gap < 156 + voiceSpace + 44 * z;
  const editLeft = barEnd * z + (compact ? 6 : 14);
  const editRight = editLeft + (compact ? 34 : 136);
  const available = (left: number, right: number) =>
    right + 4 <= freeEnd * z &&
    !Array.from(a.boxes.keys()).some((id) => {
      if (!a.current[id] || a.concealed(id)) return false;
      const b = box(id);
      return b.top < 50 && b.left < right && b.left + b.width > left;
    });
  const fits = available(editLeft, editRight + voiceSpace);
  const themeLeft = editRight + 5 + voiceSpace;
  const headerTop = Math.max(3, ((a.boxes.get("Radar")?.h ?? 56) * z) / 2 - 15);
  const themeFits = (size: number) => available(themeLeft, themeLeft + size + 44 * z);
  const themeLabel = themeFits(104);
  const rowEnd =
    Math.max(
      ...["Station", "Customize", "Radar", "Logo", "National controls"].map((id) => {
        const b = a.boxes.get(id);
        return b ? b.y + b.h : 0;
      }),
    ) * z;
  const after = Math.max(rowEnd, selected.top + selected.height) + 12;
  const toolbarWidth = Math.min(444, innerWidth - 16);
  const toolLeft =
    8 + clamp(selected.left + selected.width / 2 - toolbarWidth / 2 - 8, innerWidth - toolbarWidth - 16);
  const toolTop =
    after + 98 < innerHeight ? after : selected.top > 108 ? selected.top - 106 : innerHeight - 108;
  // Keep the command strip clear of the inspector, playback and selected item.
  const commandBottom = a.boxes.has("Model playback") ? innerHeight * 0.75 : innerHeight * 0.9;
  const crossesStrip = (y: number, h: number) => y < commandBottom + 6 && y + h > commandBottom - 110;
  const moveStrip = crossesStrip(toolTop, 96) || crossesStrip(selected.top, selected.height);
  const commandY = toolTop < innerHeight / 2 ? innerHeight - 110 : Math.min(rowEnd + 20, innerHeight * 0.26);
  const actions = {
    onPointerMove: (e: PointerEvent<HTMLElement>) => a.move(e),
    onPointerUp: (e: PointerEvent<HTMLElement>) => a.end(true, e.pointerId),
    onPointerCancel: (e: PointerEvent<HTMLElement>) => a.end(false, e.pointerId),
    onLostPointerCapture: (e: PointerEvent<HTMLElement>) => a.end(false, e.pointerId),
  };
  return (
    <>
      {!editing && !quick && voice && (
        <div className="rr-voice" style={fits ? { left: editRight + 5, top: headerTop } : { left: 155, top: rowEnd + 12 }}>
          {voice}
        </div>
      )}
      {!editing && !quick && fits && (themeLabel || themeFits(34)) && (
        <ThemeButton className={themeLabel ? "rr-themes" : "rr-themes compact"} label={themeLabel}
          style={{ left: themeLeft, top: headerTop }} />
      )}
      {!editing && !quick && (
        <button
          className={compact && fits ? "rr-start compact" : "rr-start"}
          aria-label="Edit layout"
          aria-keyshortcuts="E"
          title="Edit layout (E) · Drag tabs or controls to split and resize"
          style={
            fits
              ? { left: editLeft, top: headerTop }
              : { left: 12, top: rowEnd + 12 }
          }
          onClick={() => (flex ? flex() : a.start())}
        >
          <Pencil size={15} />
          {(!compact || !fits) && (
            <>
              Edit layout<kbd>E</kbd>
            </>
          )}
        </button>
      )}
      {!editing &&
        Object.entries(a.current).map(([id, v]) => {
          const parent = parentOf.get(id);
          if (!v.drawer || v.hidden || !a.boxes.has(id) || (parent && a.concealed(parent))) return null;
          const b = box(id),
            folded = a.isFolded(id);
          return (
            <button
              className="rr-drawer"
              key={id}
              aria-expanded={!folded}
              title={(folded ? "Show " : "Collapse ") + id}
              style={{
                left: clamp(b.left + b.width / 2 - (folded ? 68 : 15), innerWidth - 140),
                top: folded
                  ? clamp(b.top, innerHeight - 30)
                  : b.top > 34
                    ? b.top - 29
                    : Math.min(innerHeight - 29, b.top + b.height),
              }}
              onClick={() => a.fold(id)}
            >
              {folded ? (
                <>
                  <ChevronsDown size={14} />
                  {id}
                </>
              ) : (
                <ChevronsUp size={14} />
              )}
            </button>
          );
        })}
      {a.boxes.has("Logo") && (!a.concealed("Logo") || quick) && (
        <span className="rr-logo" aria-hidden="true" style={box("Logo")} />
      )}
      {(editing || quick) && (
        <div
          className={editing ? "rr-arrange" : "rr-quick"}
          role={editing ? "dialog" : undefined}
          aria-modal={editing || undefined}
          aria-label="Arrange radar controls"
          onContextMenu={(e) => e.preventDefault()}
        >
          {a.visible().map((id) => (
            <div
              key={id}
              data-part={id}
              title={id}
              data-locked={!!a.current[id]?.locked || undefined}
              data-hidden={!!a.current[id]?.hidden || undefined}
              style={box(id)}
              className={"rr-zone" + (editing && name === id ? " selected" : "")}
              onPointerDown={(e) => a.begin(e, id)}
              {...actions}
              onDoubleClick={() => {
                if (groups[id]) a.toggleDetail();
              }}
            >
              {editing && (
                <small>
                  {a.current[id]?.locked && <Lock size={12} />}
                  {a.current[id]?.hidden && <EyeOff size={12} />}
                  {id}
                </small>
              )}
              {editing &&
                name === id &&
                !locked &&
                ["nw", "ne", "sw", "se", "n", "s", "e", "w"].map((c) => (
                  <i
                    title="Resize · Double-click to restore size"
                    onDoubleClick={(e) => {
                      e.stopPropagation();
                      a.change({ scale: 1, sy: undefined });
                    }}
                    data-corner={c}
                    key={c}
                    onPointerDown={(e) => a.begin(e, id, c)}
                  />
                ))}
            </div>
          ))}
          {a.edge && <div className={"rr-drop " + a.edge}>Dock {a.edge}</div>}
          {a.guides[0] != null && (
            <div className="rr-guide" style={{ left: a.guides[0] * z, top: 0, height: "100%" }} />
          )}
          {a.guides[1] != null && (
            <div className="rr-guide" style={{ top: a.guides[1] * z, left: 0, width: "100%" }} />
          )}
          {editing && (
            <div
              className="rr-dock"
              tabIndex={-1}
              ref={dock}
              style={
                { "--rr-strip": (moveStrip ? commandY : commandBottom - 100) + "px" } as React.CSSProperties
              }
            >
              <div
                className="rr-grip"
                title="Move editor"
                onPointerDown={(e) => {
                  const r = dock.current!.getBoundingClientRect();
                  grip.current = { x: e.clientX - r.x, y: e.clientY - r.y };
                  e.currentTarget.setPointerCapture(e.pointerId);
                }}
                onPointerMove={(e) => {
                  if (!grip.current) return;
                  const node = dock.current!;
                  const parent = node.parentElement!.getBoundingClientRect();
                  Object.assign(node.style, {
                    transform: "none",
                    left:
                      clamp(e.clientX - parent.x - grip.current.x, parent.width - node.offsetWidth) + "px",
                    top:
                      clamp(e.clientY - parent.y - grip.current.y, parent.height - node.offsetHeight) + "px",
                    bottom: "auto",
                  });
                }}
                onLostPointerCapture={() => {
                  grip.current = null;
                }}
              >
                <GripVertical size={18} />
              </div>
              <div className="rr-arrange-content">
                <div className="rr-arrange-title">
                  <Pencil size={16} /> Map overlays{" "}
                  <span role="status">
                    {a.message ||
                      (a.detail
                        ? "Drag individual controls · Pull corners to resize"
                        : "Drag to move · Pull edges or corners to resize")}
                  </span>
                  <button
                    title="Undo (Ctrl Z)"
                    aria-label="Undo"
                    disabled={!a.canUndo}
                    onClick={() => a.jump(-1)}
                  >
                    <Undo2 />
                  </button>
                  <button
                    title="Redo (Ctrl Shift Z)"
                    aria-label="Redo"
                    disabled={!a.canRedo}
                    onClick={() => a.jump(1)}
                  >
                    <Redo2 />
                  </button>
                  <button
                    title="Restore all original positions and sizes"
                    disabled={!Object.keys(a.current).length}
                    onClick={() => a.reset(true)}
                  >
                    Reset all
                  </button>
                </div>
                <div className="rr-arrange-actions">
                  <button
                    aria-pressed={a.magnetic}
                    aria-label="Snap to guides"
                    title="Snap to guides · hold Alt to bypass"
                    onClick={() => a.toggleSnap()}
                  >
                    <Magnet />
                  </button>
                  <button
                    aria-pressed={a.detail}
                    title="Move individual station, playback, zoom and 3D controls"
                    onClick={() => a.toggleDetail()}
                  >
                    {a.detail ? <Group /> : <Ungroup />}Individual
                  </button>
                  <button className="rr-cancel" onClick={() => a.close(false)}>
                    Cancel
                  </button>
                  <button className="rr-done" onClick={() => a.close(true)}>
                    <Check />
                    Done
                  </button>
                </div>
              </div>
            </div>
          )}
          {editing && (
            <div
              className="rr-dock rr-inspector"
              style={{
                left: toolLeft,
                top: toolTop,
                width: toolbarWidth,
                visibility: a.dragging ? "hidden" : "visible",
              }}
              role="group"
              aria-label={name + " options"}
            >
              <div className="rr-arrange-actions">
                <button
                  className="rr-move"
                  title="Drag to move"
                  aria-label="Drag to move"
                  disabled={locked}
                  onPointerDown={(e) => a.begin(e, name)}
                  {...actions}
                >
                  <Move />
                </button>
                <label>
                  <select
                    aria-label="Selected control"
                    value={name}
                    onChange={(e) => {
                      a.select(e.target.value);
                      dock.current?.focus({ preventScroll: true });
                    }}
                  >
                    {Array.from(a.boxes.keys()).map((k) => (
                      <option value={k} key={k}>
                        {k}
                        {a.current[k]?.hidden ? " (hidden)" : ""}
                      </option>
                    ))}
                  </select>
                  <ChevronDown />
                </label>
                <button
                  title="Smaller (−)"
                  aria-label="Smaller"
                  disabled={locked || size <= 65}
                  onClick={() => a.adjust(0, 0, -0.1)}
                >
                  <Minus />
                </button>
                <output title={Math.round(selected.width) + " × " + Math.round(selected.height) + " px"}>
                  {size}%
                </output>
                <button
                  title="Larger (+)"
                  aria-label="Larger"
                  disabled={locked || size >= 300}
                  onClick={() => a.adjust(0, 0, 0.1)}
                >
                  <Plus />
                </button>
                <button
                  aria-label="Reset selected control"
                  title="Reset selected control"
                  onClick={() => a.reset()}
                >
                  <RotateCcw />
                </button>
              </div>
              <div className="rr-arrange-actions">
                {(
                  [
                    ["left", PanelLeft],
                    ["top", PanelTop],
                    ["bottom", PanelBottom],
                    ["right", PanelRight],
                  ] as const
                ).map(([side, Icon]) => (
                  <button
                    key={side}
                    aria-label={"Dock " + side}
                    title={"Dock " + side}
                    disabled={locked}
                    onClick={() => a.dock(side)}
                  >
                    <Icon />
                  </button>
                ))}
                <span className="rr-rule" />
                <button
                  aria-label={locked ? "Unlock" : "Lock position"}
                  title={locked ? "Unlock" : "Lock position"}
                  aria-pressed={locked}
                  onClick={() => a.change({ locked: !locked })}
                >
                  {locked ? <Lock /> : <Unlock />}
                </button>
                {!protectedControl(name) && (
                  <button
                    aria-label={pos?.hidden ? "Show control" : "Hide control"}
                    title={pos?.hidden ? "Show control" : "Hide control"}
                    aria-pressed={!!pos?.hidden}
                    onClick={() => a.change({ hidden: !pos?.hidden })}
                  >
                    {pos?.hidden ? <EyeOff /> : <Eye />}
                  </button>
                )}
                {!isLayer(name) && (
                  <button
                    aria-label="Dim control"
                    title="Dim control"
                    aria-pressed={!!pos?.dim}
                    onClick={() => a.change({ dim: !pos?.dim })}
                  >
                    <Contrast />
                  </button>
                )}
                {shortcuts.includes(name) && (
                  <button
                    aria-label="Duplicate shortcut"
                    title="Duplicate shortcut"
                    disabled={!!a.current[name + copySuffix]}
                    onClick={() => a.duplicate()}
                  >
                    <Copy />
                  </button>
                )}
                {!protectedControl(name) && (
                  <button
                    title="Make collapsible after Done"
                    aria-pressed={!!pos?.drawer}
                    onClick={() => a.change({ drawer: !pos?.drawer })}
                  >
                    <ChevronsUp />
                    Drawer
                  </button>
                )}
                {copy && (
                  <button
                    title="Remove copy"
                    onClick={() => {
                      a.reset();
                      a.select(name.slice(0, -copySuffix.length));
                    }}
                  >
                    Remove
                  </button>
                )}
              </div>
            </div>
          )}
        </div>
      )}
    </>
  );
}
