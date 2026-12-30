import { useLayoutEffect, useRef, useState } from "react";
import {
  Check, ChevronLeft, ChevronRight, Images, Map as MapIcon, PanelBottom, PanelsTopLeft,
  SlidersHorizontal, X, ZoomIn,
} from "lucide-react";
import { defaultDesktopLayout } from "./dock-preference";
import styles from "./templates.css";
import focusThumb from "./previews/focus-thumb.webp";
import focusShot from "./previews/focus.webp";
import stationThumb from "./previews/station-thumb.webp";
import stationShot from "./previews/station.webp";
import watchThumb from "./previews/watch-thumb.webp";
import watchShot from "./previews/watch.webp";
import compareThumb from "./previews/compare-thumb.webp";
import compareShot from "./previews/compare.webp";
import replayThumb from "./previews/replay-thumb.webp";
import replayShot from "./previews/replay.webp";
import fieldThumb from "./previews/field-thumb.webp";
import fieldShot from "./previews/field.webp";
import layersThumb from "./previews/layers-thumb.webp";
import layersShot from "./previews/layers.webp";
import volumeThumb from "./previews/volume-thumb.webp";
import volumeShot from "./previews/volume.webp";
import forecastThumb from "./previews/forecast-thumb.webp";
import forecastShot from "./previews/forecast.webp";
import wideThumb from "./previews/wide-thumb.webp";
import wideShot from "./previews/wide.webp";

export const panels = ["Map", "Views", "Station", "Products", "Tools", "Scale", "Playback"] as const;
export type Panel = (typeof panels)[number];
export const features = [
  "Events",
  "Compare",
  "Field tools",
  "Structure",
  "History",
  "Charts",
  "Model time",
  "Bulletin",
  "Colors",
  "Reports",
] as const;
type Slot = Panel | (typeof features)[number] | "Warnings" | "Places" | "Forecast" | "Layers" | "Pin";
export type Tile = { weight: number } & ({ tabs: Slot[] } | { split: Tile[] });
const pane = (weight: number, ...tabs: Slot[]): Tile => ({ weight, tabs });
const split = (weight: number, ...children: Tile[]): Tile => ({ weight, split: children });

// Tiles split across, then alternate vertically and horizontally. Diagrams
// simplify the defining regions so even narrow shelves read at toolbar size.
export const templates = [
  {
    id: "focus",
    diagram: [[2, 3, 20, 18]],
    thumb: new URL(focusThumb, import.meta.url).href,
    screenshot: new URL(focusShot, import.meta.url).href,
    name: "Open sky",
    hint: "Full-width radar with a single control shelf.",
    category: "Everyday",
    tiles: [
      split(100, pane(88, "Map"), pane(12, "Playback", "Products", "Station", "Scale", "Views", "Tools")),
    ],
  },
  {
    id: "station",
    diagram: [[2, 3, 5, 18], [9, 3, 13, 12], [9, 17, 13, 4]],
    thumb: new URL(stationThumb, import.meta.url).href,
    screenshot: new URL(stationShot, import.meta.url).href,
    name: "Station console",
    hint: "Station and product controls on the left, playback below the map.",
    category: "Analysis",
    tiles: [
      split(22, pane(33, "Station", "Places"), pane(48, "Products", "Tools"), pane(19, "Scale", "Colors")),
      split(78, pane(87, "Map"), pane(13, "Playback", "Views")),
    ],
  },
  {
    id: "watch",
    diagram: [[2, 3, 20, 3], [2, 8, 13, 8], [17, 8, 5, 8], [2, 18, 20, 3]],
    thumb: new URL(watchThumb, import.meta.url).href,
    screenshot: new URL(watchShot, import.meta.url).href,
    name: "Warning desk",
    hint: "Read a warning alongside its footprint and time.",
    category: "Monitoring",
    tiles: [
      split(
        100,
        pane(12, "Warnings", "Reports"),
        split(75, pane(76, "Map"), pane(24, "Bulletin", "Places")),
        pane(13, "Playback", "Station", "Products"),
      ),
    ],
  },
  {
    id: "compare",
    diagram: [[2, 3, 9, 14], [13, 3, 9, 14], [2, 19, 20, 2]],
    thumb: new URL(compareThumb, import.meta.url).href,
    screenshot: new URL(compareShot, import.meta.url).href,
    name: "Linked radar",
    hint: "Check intensity and velocity at the same point.",
    category: "Analysis",
    tiles: [split(100, pane(87, "Map"), pane(13, "Playback", "Compare", "Charts", "Products"))],
  },
  {
    id: "replay",
    diagram: [[2, 3, 20, 9], [2, 14, 20, 3], [2, 19, 20, 2]],
    thumb: new URL(replayThumb, import.meta.url).href,
    screenshot: new URL(replayShot, import.meta.url).href,
    name: "Case review",
    hint: "Scrub a storm, then check another product.",
    category: "Analysis",
    tiles: [split(100, pane(68, "Map"), pane(19, "History", "Events"), pane(13, "Products", "Station"))],
  },
  {
    id: "field",
    diagram: [[2, 3, 13, 18], [17, 3, 5, 6], [17, 11, 5, 4], [17, 17, 5, 4]],
    thumb: new URL(fieldThumb, import.meta.url).href,
    screenshot: new URL(fieldShot, import.meta.url).href,
    name: "On location",
    hint: "Keep location and measuring tools within thumb reach.",
    category: "Everyday",
    tiles: [
      pane(81, "Map"),
      split(
        19,
        pane(46, "Places", "Warnings"),
        pane(34, "Field tools", "Tools"),
        pane(20, "Playback", "Products"),
      ),
    ],
  },
  {
    id: "layers",
    diagram: [[17, 3, 5, 12], [17, 17, 5, 4], [2, 3, 13, 12], [2, 17, 13, 4]],
    thumb: new URL(layersThumb, import.meta.url).href,
    screenshot: new URL(layersShot, import.meta.url).href,
    name: "Layer stack",
    hint: "Order overlays and read the selected layer’s scale.",
    category: "Analysis",
    tiles: [
      split(78, pane(87, "Map"), pane(13, "Playback", "Views")),
      split(22, pane(74, "Layers", "Tools"), pane(26, "Scale", "Colors")),
    ],
  },
  {
    id: "volume",
    diagram: [[2, 3, 11, 12], [2, 17, 11, 4], [15, 3, 7, 8], [15, 13, 7, 8]],
    thumb: new URL(volumeThumb, import.meta.url).href,
    screenshot: new URL(volumeShot, import.meta.url).href,
    name: "Storm column",
    hint: "Check heights, tilt and slices beside the scan.",
    category: "Analysis",
    tiles: [
      split(76, pane(87, "Map"), pane(13, "Playback", "Station")),
      split(24, pane(49, "Structure", "Charts"), pane(51, "Products", "Scale")),
    ],
  },
  {
    id: "forecast",
    diagram: [[2, 3, 20, 11], [2, 16, 4, 5], [8, 16, 6, 5], [16, 16, 6, 5]],
    thumb: new URL(forecastThumb, import.meta.url).href,
    screenshot: new URL(forecastShot, import.meta.url).href,
    name: "Point outlook",
    hint: "Compare a pinned location with its guidance.",
    category: "Everyday",
    tiles: [
      split(
        100,
        pane(75, "Map"),
        split(
          25,
          pane(22, "Pin", "Places"),
          pane(42, "Playback", "Station"),
          pane(36, "Forecast", "Model time"),
        ),
      ),
    ],
  },
  {
    id: "wide",
    diagram: [[2, 3, 20, 4], [2, 9, 14, 12], [18, 9, 4, 12]],
    thumb: new URL(wideThumb, import.meta.url).href,
    screenshot: new URL(wideShot, import.meta.url).href,
    name: "Panorama",
    hint: "Play a loop above a wide map with a station rail.",
    category: "Monitoring",
    tiles: [
      split(
        100,
        pane(13, "Playback", "Views"),
        split(
          87,
          pane(81, "Map"),
          split(19, pane(38, "Station", "Warnings"), pane(62, "Products", "Tools", "Scale")),
        ),
      ),
    ],
  },
];
export type Template = (typeof templates)[number];
export const findTemplate = (id: string | null) => templates.find((item) => item.id === id);
export const desktopTemplates = [
  ...templates.filter((item) => item.id === defaultDesktopLayout),
  ...templates.filter((item) => item.id !== defaultDesktopLayout),
];

export function LayoutMap({ template }: { template?: Template }) {
  if (!template) return <PanelsTopLeft aria-hidden="true" />;
  return (
    <svg className="rt-map" aria-hidden="true" viewBox="0 0 24 24" stroke="currentColor" fill="currentColor">
      {template.diagram.map(([x, y, width, height], i) => (
        <rect
          key={i}
          x={x}
          y={y}
          width={width}
          height={height}
          rx={1.1}
          strokeWidth={1.35}
          fillOpacity={i === 0 ? 0.88 : 0.2}
        />
      ))}
    </svg>
  );
}

type PickerProps = {
  anchor?: HTMLButtonElement;
  onFlex?: () => void;
  onFullMap?: () => void;
  onCustomize?: () => void;
  current?: Template;
  onPick: (template?: Template) => void;
  onClose: () => void;
};
export function TemplatePicker({ anchor, current, onPick, onClose, onFullMap, onCustomize, onFlex }: PickerProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const [compact, setCompact] = useState(!!anchor);
  const [category, filter] = useState("All");
  const [preview, setPreview] = useState<number | null>(null);
  const dismiss = () => (preview === null ? onClose() : setPreview(null));
  const item = preview === null ? null : templates[preview];
  function step(direction: number) {
    const visible = templates
      .map((t, i) => (category === "All" || t.category === category ? i : -1))
      .filter((i) => i >= 0);
    setPreview((i) =>
      i === null ? null : visible[(visible.indexOf(i) + direction + visible.length) % visible.length],
    );
  }
  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  useLayoutEffect(() => {
    if (!anchor) return;
    const dialog = ref.current!;
    if (!compact) {
      dialog.querySelector<HTMLButtonElement>(".rt-filter button")?.focus();
      return;
    }
    const position = () => {
      const { left, bottom } = anchor.getBoundingClientRect();
      dialog.style.setProperty("--rt-top", `${bottom + 5}px`);
      dialog.style.setProperty("--rt-left", `${left}px`);
    };
    position();
    const selected = dialog.querySelector<HTMLButtonElement>('[data-template][aria-pressed="true"]');
    (selected ?? dialog.querySelector<HTMLButtonElement>("[data-template]"))?.focus();
    window.addEventListener("resize", position);
    return () => window.removeEventListener("resize", position);
  }, [anchor, compact]);
  return (
    <dialog
      ref={ref}
      className={compact ? "rt-dialog rt-compact" : "rt-dialog"}
      aria-labelledby="rt-title"
      onKeyDown={(e) => {
        e.stopPropagation();
        if (item && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
          e.preventDefault();
          step(e.key === "ArrowLeft" ? -1 : 1);
        } else if (e.key === "Escape") {
          e.preventDefault();
          dismiss();
        }
      }}
      onCancel={(e) => {
        e.preventDefault();
        dismiss();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) dismiss();
      }}
    >
      <style>{styles}</style>
      {item && <Screenshot item={item} step={step} onClose={dismiss} onUse={() => onPick(item)} />}
      {compact ? (
        <LayoutMaps current={current} onPick={onPick} onClose={onClose} onPreviews={() => setCompact(false)} />
      ) : (
        <>
          <div className="rt-heading">
            <div>
              <h2 id="rt-title">Radar layouts</h2>
              <p>Choose a layout to use it immediately. Your radar stays in place.</p>
            </div>
            <div className="rt-filter" role="group" aria-label="Filter layouts">
              {["All", "Everyday", "Analysis", "Monitoring"].map((c) => (
                <button key={c} aria-pressed={category === c} onClick={() => filter(c)}>
                  {c}
                </button>
              ))}
            </div>
            <button type="button" aria-label="Close templates" onClick={onClose}>
              <X size={20} />
            </button>
          </div>
          <div className="rt-grid">
            {templates.map((t, i) => (
              <div className="rt-card" key={t.id} hidden={category !== "All" && t.category !== category}>
                <button type="button" data-template={t.id} aria-pressed={t === current} onClick={() => onPick(t)}>
                  <img className="rt-thumb" src={t.thumb} width={514} height={333} alt="" />
                  <strong>
                    {t.name}
                    {t === current ? (
                      <b className="rt-action">
                        <Check size={16} /> In use
                      </b>
                    ) : (
                      <ChevronRight size={16} />
                    )}
                  </strong>
                  <span>{t.hint}</span>
                </button>
                <button
                  type="button"
                  className="rt-enlarge"
                  aria-label={"Enlarge " + t.name}
                  title="Enlarge screenshot"
                  onClick={() => setPreview(i)}
                >
                  <ZoomIn size={17} />
                </button>
              </div>
            ))}
          </div>
        </>
      )}
      <div className="rt-footer">
        {onFullMap && (
          <button type="button" className="rt-full-map" onClick={onFullMap}>
            {compact && <MapIcon aria-hidden="true" />} Full map
          </button>
        )}
        {onFlex && (
          <button type="button" className="rt-flex" onClick={onFlex}>
            <PanelsTopLeft size={16} /> My workspace
          </button>
        )}
        <button type="button" className="rt-my-dock" onClick={() => onPick()}>
          <PanelBottom size={16} aria-hidden="true" /> My dock
        </button>
        {onCustomize ? (
          <button type="button" onClick={onCustomize}>
            {compact && <SlidersHorizontal aria-hidden="true" />} Radar controls
          </button>
        ) : (
          <span>Use the layout icon in the header to switch layouts or return to the full map.</span>
        )}
        {!compact && (
          <>
            <span className="rt-caption">Dallas replay · Oct 20, 2019</span>
            <button type="button" onClick={onClose}>
              Cancel
            </button>
          </>
        )}
      </div>
    </dialog>
  );
}

function LayoutMaps({
  current, onPick, onClose, onPreviews,
}: Pick<PickerProps, "current" | "onPick" | "onClose"> & { onPreviews: () => void }) {
  return (
    <>
      <div className="rt-map-heading">
        <h2 id="rt-title">Radar layouts</h2>
        <button type="button" className="rt-previews" onClick={onPreviews}>
          <Images aria-hidden="true" /> Previews
        </button>
        <button type="button" aria-label="Close templates" onClick={onClose}>
          <X aria-hidden="true" />
        </button>
      </div>
      <div
        className="rt-maps"
        onKeyDown={(event) => {
          const buttons = event.currentTarget.querySelectorAll("button");
          const i = Array.from(buttons).indexOf(event.target as HTMLButtonElement);
          if (i < 0) return;
          const targets: Record<string, number> = {
            ArrowLeft: i - 1, ArrowRight: i + 1, ArrowUp: i - 2, ArrowDown: i + 2,
            Home: 0, End: buttons.length - 1,
          };
          const next = targets[event.key];
          if (next === undefined) return;
          event.preventDefault();
          buttons[next]?.focus();
        }}
      >
        {desktopTemplates.map((t) => (
          <button
            type="button"
            key={t.id}
            data-template={t.id}
            aria-pressed={current === t}
            title={t.hint}
            onClick={() => onPick(t)}
          >
            <LayoutMap template={t} />
            {t.name}
            {current === t && <Check className="rt-check" aria-hidden="true" />}
          </button>
        ))}
      </div>
    </>
  );
}

function Screenshot({
  item,
  step,
  onClose,
  onUse,
}: {
  item: Template;
  step: (direction: number) => void;
  onClose: () => void;
  onUse: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  return (
    <dialog
      className="rt-preview"
      ref={ref}
      aria-label="Layout screenshot"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          e.stopPropagation();
          onClose();
        }
      }}
    >
      <div className="rt-heading">
        <button type="button" aria-label="Previous screenshot" onClick={() => step(-1)}>
          <ChevronLeft />
        </button>
        <button type="button" aria-label="Next screenshot" onClick={() => step(1)}>
          <ChevronRight />
        </button>
        <strong aria-live="polite">{item.name}</strong>
        <span>Dallas replay · Oct 20, 2019</span>
        <button type="button" aria-label="Close screenshot" onClick={onClose}>
          <X />
        </button>
      </div>
      <div className="rt-photo">
        <img
          key={item.id}
          src={item.screenshot}
          alt={item.name + " default layout"}
          onError={(e) => {
            if (e.currentTarget.src !== item.thumb) e.currentTarget.src = item.thumb;
          }}
        />
      </div>
      <div className="rt-footer">
        <button type="button" onClick={onClose}>
          Back to templates
        </button>
        <span>{item.hint}</span>
        <button type="button" className="rt-use" onClick={onUse}>
          Use layout
        </button>
      </div>
    </dialog>
  );
}
