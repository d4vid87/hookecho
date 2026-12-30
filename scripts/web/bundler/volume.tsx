// Storm volume is loaded by its own iframe. The renderer and scientific
// controls keep their identity when FlexLayout moves a group between docks.
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal, flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import type { RadarDock } from "./dock";
import { Voice } from "./voice";
import {
  ArrowLeft,
  Box,
  ChartLine,
  ChartNoAxesColumn,
  ChevronDown,
  ChevronFirst,
  ChevronLast,
  ChevronLeft,
  ChevronRight,
  CircleHelp,
  Columns2,
  Ellipsis,
  Hexagon,
  Layers,
  Layers2,
  LocateFixed,
  Maximize,
  Minus,
  PanelsTopLeft,
  Plus,
  SlidersHorizontal,
  Spline,
} from "lucide-react";

const el = (id: string) => document.getElementById(id)!;
type Product = { name: string };
type Catalog = Record<string, Product>;

function Source({ catalog }: { catalog: Catalog }) {
  return (
    <section className="observations" aria-label="Observation and measurements">
      <div className="meta" id="scanInfo">
        <div className="stationRow">
          <strong id="location" hidden>
            <span id="station" />
          </strong>
          <span className="archive" role="status">
            Archive
          </span>
          <label>
            <select id="scan" aria-label="Archived Level II volume">
              <option value="KTLX">Moore, Oklahoma</option>
              <option value="KBMX">Central Alabama</option>
              <option value="KTLH">Tallahassee, Florida</option>
            </select>
          </label>
          <select id="cases" aria-label="Scan source" hidden>
            <option value="map">Map center</option>
            <optgroup label="Historical scans">
              <option value="dallas">Dallas · 2019</option>
              <option value="moore">Moore · 2013</option>
              <option value="reno">El Reno · 2013</option>
              <option value="bridge">Bridge Creek · 1999</option>
            </optgroup>
          </select>
          <ChevronDown />
        </div>
        <div className="transport">
          <button id="refresh">Refresh</button>
          <div id="steps" role="group" aria-label="Scan navigation" hidden>
            <button id="first" aria-label="First scan" title="First scan">
              <ChevronFirst />
            </button>
            <button id="prev" aria-label="Previous scan" title="Previous scan">
              <ChevronLeft />
            </button>
            <button id="next" aria-label="Next scan" title="Next scan">
              <ChevronRight />
            </button>
            <button id="last" aria-label="Latest scan" title="Latest scan">
              <ChevronLast />
            </button>
          </div>
          <button id="replay" hidden disabled>
            Loop scans
          </button>
        </div>
        <div className="clock" aria-live="polite">
          <strong id="period" />
          <span className="context">
            <span className="coords">
              Level II · <span id="date" />
            </span>
            <span id="tilts" />
            <span id="history" />
          </span>
        </div>
      </div>
      <div id="products" hidden>
        <select id="product" aria-label="Radar product" disabled>
          {["ref", "vel", "cc", "zdr", "srv", "sw", "rot", "kdp"].map((key) => (
            <option value={key} key={key}>
              {catalog[key].name}
            </option>
          ))}
        </select>
        <ChevronDown />
      </div>
      <div id="empty" role="status" hidden />
      <div id="selection" hidden>
        <div className="metric">
          <small id="status" />
          <span>
            <b id="dbz" /> <span id="unit" />
          </span>
        </div>
        <div className="metric">
          <small>Beam height</small>
          <span>
            <b id="height" /> / <span id="feet" />
          </span>
        </div>
      </div>
    </section>
  );
}

function Header({ command }: { command: RadarDock }) {
  const [open, menu] = useState(false);
  const menuButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    function outside(event: PointerEvent) {
      if (!(event.target as Element).closest(".utilities")) menu(false);
    }
    function escape(event: KeyboardEvent) {
      if (event.key !== "Escape") return;
      event.stopImmediatePropagation();
      menu(false);
      menuButton.current?.focus();
    }
    document.addEventListener("pointerdown", outside);
    window.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("pointerdown", outside);
      window.removeEventListener("keydown", escape, true);
    };
  }, [open]);
  return (
    <header aria-label="Storm volume">
      <div className="brand">
        <button id="back" hidden aria-label="Back to Map" title="Back to Map">
          <ArrowLeft />
          <span>Map</span>
        </button>
        <span id="logo" />
        <span>Storm volume</span>
      </div>
      <div id="views">
        <div className="seg" role="group" aria-label="View">
          <button data-view="3d" aria-pressed="true">
            <Box />
            3D
          </button>
          <button data-view="top" aria-pressed="false">
            <Layers2 />
            Top
          </button>
          <button data-view="slice" aria-pressed="false">
            <Columns2 />
            Slice
          </button>
        </div>
        <button id="cut" aria-pressed="false">
          <Spline />
          <span id="drawLabel">Draw slice</span>
        </button>
      </div>
      <nav aria-label="Workspace">
        <Voice command={command} volume />
        <button id="split" hidden aria-pressed="false">
          <Columns2 />
          <span id="splitLabel">Split</span>
        </button>
        <div className="utilities">
          <button
            id="more"
            ref={menuButton}
            aria-label="Workspace options"
            aria-expanded={open}
            aria-controls="commands"
            onClick={() => menu(!open)}
          >
            <Ellipsis />
          </button>
          <div id="commands" className={open ? "open" : ""} onClick={() => menu(false)}>
            <button id="editVolume" aria-expanded="false">
              <PanelsTopLeft />
              Edit layout
            </button>
            <button
              id="appearance"
              aria-label="Display settings"
              title="Display settings"
              aria-controls="looks"
              aria-expanded="false"
            >
              <SlidersHorizontal />
              <span>Display settings</span>
            </button>
            <button id="about" title="How to read this volume" aria-label="Reading this view">
              <CircleHelp />
              <span>Help</span>
            </button>
          </div>
        </div>
      </nav>
    </header>
  );
}

function Camera() {
  return (
    <div className="zoom" role="group" aria-label="Camera">
      <button id="peak" title="Focus strongest return">
        <LocateFixed />
        <span id="peakLabel">Peak</span>
      </button>
      <button id="plus" aria-label="Zoom in" title="Zoom in">
        <Plus />
      </button>
      <button id="minus" aria-label="Zoom out" title="Zoom out">
        <Minus />
      </button>
      <button id="reset" title="Fit full scan" aria-label="Fit full scan">
        <Maximize />
        Fit
      </button>
    </div>
  );
}

// Keep the renderer's range authoritative. Entry uses that same product's
// bounds and precision, including the inverted (maximum) correlation filter.
function Filter() {
  const [entry, setEntry] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    if (!entry) return;
    const input = field.current!,
      slider = el("floor") as HTMLInputElement;
    input.min = slider.min;
    input.max = slider.max;
    input.step = slider.step;
    input.value = slider.value;
    input.focus();
    input.select();
    const observer = new MutationObserver(() => setEntry(false));
    observer.observe(slider, { attributes: true, attributeFilter: ["min", "max", "step"] });
    return () => observer.disconnect();
  }, [entry]);
  function finish(save: boolean) {
    const input = field.current!;
    if (save && input.value && input.validity.valid) {
      const slider = el("floor") as HTMLInputElement;
      slider.value = input.value;
      slider.dispatchEvent(new Event("input"));
    }
    setEntry(false);
  }
  return (
    <div className="filter">
      <div>
        <label htmlFor="floor" id="minimum">
          Minimum return
        </label>
        <button id="threshold" title="Edit filter value" hidden={entry} onClick={() => setEntry(true)} />
        {entry && (
          <input
            type="number"
            required
            ref={field}
            aria-label="Filter value"
            onBlur={() => finish(true)}
            onKeyDown={(event) => {
              if (!["Enter", "Escape"].includes(event.key)) return;
              event.preventDefault();
              event.stopPropagation();
              if (event.key === "Enter" && !event.currentTarget.reportValidity()) return;
              finish(event.key === "Enter");
              requestAnimationFrame(() => el("threshold").focus());
            }}
          />
        )}
      </div>
      <input id="floor" type="range" min="-32" max="95" defaultValue="35" step=".5" />
    </div>
  );
}

function Analysis() {
  const [expanded, setExpanded] = useState(false);
  return (
    <footer className={expanded ? "expanded" : ""}>
      <button id="expandAnalysis" onClick={() => setExpanded(!expanded)} aria-expanded={expanded}>
        Analysis <ChevronDown />
      </button>
      <div id="controls">
        <div className="tools">
          <button id="iso" aria-pressed="false">
            <Hexagon />
            Isosurface
          </button>
          <button id="shell" title="Show faint echoes up to 15 dBZ below the minimum" aria-pressed="false">
            <Layers />
            Outer shell
          </button>
          <button id="orbit" aria-pressed="false" hidden>
            Orbit slice
          </button>
          <div id="levelBar" hidden>
            <button id="heightMode" aria-pressed="false">
              Altitude
            </button>
            <label id="levelPicker" hidden>
              <input
                type="range"
                id="level"
                min="0"
                max="18"
                step=".5"
                defaultValue="2"
                aria-label="Altitude above radar in km"
              />
              <output id="levelText" />
            </label>
          </div>
        </div>
        <div id="section" hidden>
          <div className="slider">
            <label htmlFor="slice" id="position">
              North–south position
            </label>
            <input id="slice" type="range" min="-40" max="40" step=".5" defaultValue="0" />
            <output htmlFor="slice" id="distance" />
          </div>
          <div className="slider" id="pivot" hidden>
            <label htmlFor="swing">Swing</label>
            <input id="swing" type="range" min="-180" max="180" defaultValue="0" />
            <output id="angleValue" htmlFor="swing">
              0°
            </output>
          </div>
        </div>
        <Filter />
        <div className="scale">
          <small>
            Height<span> exaggeration</span>
          </small>
          <div className="seg" id="scales" role="group" aria-label="Height exaggeration">
            {[1, 2, 3].map((factor) => (
              <button key={factor} data-scale={factor} aria-pressed={factor === 1}>
                {factor}×
              </button>
            ))}
          </div>
        </div>
      </div>
      <div className="legend">
        <div className="caption">
          <span id="units" />
          <span id="direction" hidden>
            ← Toward · Away →
          </span>
          <span id="fieldName" />
        </div>
        <div id="ramp" />
        <div id="ticks" />
      </div>
      <div className="actions">
        <button id="profileToggle" aria-expanded="false" aria-controls="inspector" disabled>
          <ChartNoAxesColumn />
          Profile
        </button>
        <button id="trendOpen" hidden aria-expanded="false" aria-controls="trends">
          <ChartLine />
          Trends
        </button>
      </div>
    </footer>
  );
}

function Workstation({ catalog, camera, command }: { catalog: Catalog; camera: ReactNode; command: RadarDock }) {
  useLayoutEffect(() => {
    el("logo").append(el("mark"));
  }, []);
  return (
    <>
      <Header command={command} />
      <div id="volumeEditing" hidden>
        <span id="volumeEditHint">Drag tabs to dock. Pull dividers to resize.</span>
        <span id="volumeResetHint" role="status" hidden>Default layout preview · Choose Done to save.</span>
        <select id="moveGroup" aria-label="Panel to move" />
        <select id="moveTo" aria-label="Move panel to">
          <option value="">Move to…</option>
          <option value="home">Original position</option>
          <option value="left">Left</option>
          <option value="right">Right</option>
          <option value="top">Above</option>
          <option value="bottom">Below</option>
        </select>
        <button id="positions">Positions</button>
        <button id="volumeDefault" title="Restore the default Storm volume layout">Reset layout</button>
        <button id="volumeCancel">Cancel</button>
        <button id="volumeDone">Done</button>
      </div>
      <Source catalog={catalog} />
      <div id="notice" role="status" hidden />
      <div id="derived" hidden />
      <main>
        <div id="workspaceMount" />
      </main>
      {camera}
      <Analysis />
      <div id="volumeDock" />
    </>
  );
}

export function mountChrome(catalog: Catalog, command: RadarDock) {
  const root = createRoot(el("volumeApp"));
  const camera = createPortal(<Camera />, el("stage"));
  flushSync(() => root.render(<Workstation catalog={catalog} camera={camera} command={command} />));
}
