import catalog from "../../../crates/hookecho/data/radar-layouts.json";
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
// Geometry, tab sets and layout maps are shared with native desktop.
const previews: Record<string, { thumb: string; screenshot: string }> = {
  focus: { thumb: new URL(focusThumb, import.meta.url).href, screenshot: new URL(focusShot, import.meta.url).href },
  station: { thumb: new URL(stationThumb, import.meta.url).href, screenshot: new URL(stationShot, import.meta.url).href },
  watch: { thumb: new URL(watchThumb, import.meta.url).href, screenshot: new URL(watchShot, import.meta.url).href },
  compare: { thumb: new URL(compareThumb, import.meta.url).href, screenshot: new URL(compareShot, import.meta.url).href },
  replay: { thumb: new URL(replayThumb, import.meta.url).href, screenshot: new URL(replayShot, import.meta.url).href },
  field: { thumb: new URL(fieldThumb, import.meta.url).href, screenshot: new URL(fieldShot, import.meta.url).href },
  layers: { thumb: new URL(layersThumb, import.meta.url).href, screenshot: new URL(layersShot, import.meta.url).href },
  volume: { thumb: new URL(volumeThumb, import.meta.url).href, screenshot: new URL(volumeShot, import.meta.url).href },
  forecast: { thumb: new URL(forecastThumb, import.meta.url).href, screenshot: new URL(forecastShot, import.meta.url).href },
  wide: { thumb: new URL(wideThumb, import.meta.url).href, screenshot: new URL(wideShot, import.meta.url).href },
};
export const templates = catalog.map((entry) => ({
  ...entry,
  tiles: entry.tiles as Tile[],
  ...previews[entry.id],
}));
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
